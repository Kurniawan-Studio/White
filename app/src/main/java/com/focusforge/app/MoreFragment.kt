package com.focusforge.app

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.fragment.app.Fragment
import com.google.android.material.button.MaterialButton
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.switchmaterial.SwitchMaterial
import com.google.android.material.textfield.TextInputEditText
import org.json.JSONArray
import org.json.JSONObject

class MoreFragment : Fragment() {

    private lateinit var accountName: TextView
    private lateinit var strictEnabled: SwitchMaterial
    private lateinit var blocklistCount: TextView
    private lateinit var syncStatus: TextView
    private lateinit var serverUrl: TextInputEditText
    private lateinit var leaderboard: LinearLayout
    private lateinit var routinesContainer: LinearLayout
    private lateinit var achievementsContainer: LinearLayout

    private var blocklist = ArrayList<String>()

    override fun onCreateView(
        inflater: LayoutInflater, container: ViewGroup?, savedInstanceState: Bundle?
    ): View = inflater.inflate(R.layout.fragment_more, container, false)

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        accountName = view.findViewById(R.id.accountName)
        strictEnabled = view.findViewById(R.id.strictEnabled)
        blocklistCount = view.findViewById(R.id.blocklistCount)
        syncStatus = view.findViewById(R.id.syncStatus)
        serverUrl = view.findViewById(R.id.serverUrl)
        leaderboard = view.findViewById(R.id.leaderboard)
        routinesContainer = view.findViewById(R.id.routinesContainer)
        achievementsContainer = view.findViewById(R.id.achievementsContainer)

        view.findViewById<MaterialButton>(R.id.changePinBtn).setOnClickListener { changePin() }
        view.findViewById<MaterialButton>(R.id.logoutBtn).setOnClickListener { logout() }

        strictEnabled.setOnCheckedChangeListener { _, checked -> saveStrict(enabled = checked) }
        view.findViewById<android.widget.RadioGroup>(R.id.strictModeGroup)
            .setOnCheckedChangeListener { _, _ -> saveStrict() }
        view.findViewById<MaterialButton>(R.id.pickAppsBtn).setOnClickListener { pickApps() }
        view.findViewById<MaterialButton>(R.id.usagePermBtn).setOnClickListener {
            try {
                startActivity(Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS))
            } catch (_: Throwable) {
                toast("Open Settings → Apps → Special access → Usage access")
            }
        }
        view.findViewById<MaterialButton>(R.id.overlayPermBtn).setOnClickListener {
            try {
                startActivity(
                    Intent(
                        Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                        Uri.parse("package:${requireContext().packageName}")
                    )
                )
            } catch (_: Throwable) {
                toast("Open Settings → Apps → Special access → Display over other apps")
            }
        }

        view.findViewById<MaterialButton>(R.id.saveUrlBtn).setOnClickListener {
            val url = serverUrl.text?.toString()?.trim() ?: ""
            if (url.isEmpty()) return@setOnClickListener toast("Enter a server URL first.")
            Ui.bg({ RustCore.call("sync.set_server", JSONObject().put("url", url)) }) {
                toast("Server saved.")
                refreshSync()
            }
        }
        view.findViewById<MaterialButton>(R.id.syncNowBtn).setOnClickListener { syncNow() }
        view.findViewById<MaterialButton>(R.id.submitScoreBtn).setOnClickListener {
            Ui.bg({ RustCore.call("leaderboard.submit") }) { res ->
                toast(if (res.optBoolean("ok", false)) "Score submitted!" else Ui.toastError(res))
                refreshSync()
            }
        }
        view.findViewById<MaterialButton>(R.id.refreshLbBtn).setOnClickListener { loadLeaderboard() }

        view.findViewById<MaterialButton>(R.id.addRoutineBtn).setOnClickListener { addRoutine() }

        view.findViewById<MaterialButton>(R.id.notifPermBtn).setOnClickListener {
            val intent = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, requireContext().packageName)
            try { startActivity(intent) } catch (_: Throwable) {}
        }
    }

    override fun onResume() {
        super.onResume()
        refresh()
    }

    fun refresh() {
        Ui.bg({ RustCore.call("account.status") }) { st ->
            if (view == null) return@bg
            accountName.text = st.optString("username", "—")
        }
        Ui.bg({ RustCore.call("strict.get") }) { s ->
            val v = view ?: return@bg
            strictEnabled.isChecked = s.optBoolean("enabled", false)
            val mode = s.optString("mode", "focus_only")
            v.findViewById<android.widget.RadioGroup>(R.id.strictModeGroup).check(
                if (mode == "always") R.id.modeAlways else R.id.modeFocus
            )
            blocklist.clear()
            val arr = s.optJSONArray("blocklist") ?: JSONArray()
            for (i in 0 until arr.length()) blocklist.add(arr.getString(i))
            blocklistCount.text =
                "${blocklist.size} app${if (blocklist.size == 1) "" else "s"} blocked"
        }
        refreshSync()
        loadRoutines()
        loadAchievements()
    }

    private fun refreshSync() {
        Ui.bg({ RustCore.call("sync.status") }) { st ->
            if (view == null) return@bg
            val url = st.optString("server_url", "")
            if (url.isNotEmpty() && serverUrl.text.isNullOrEmpty()) serverUrl.setText(url)
            val text = when {
                url.isEmpty() -> "Offline — everything works without internet."
                !st.optBoolean("authenticated", false) ->
                    "Server set. Tap Sync now and enter your PIN once to connect."
                else -> {
                    val last = st.optLong("last_sync_at", 0)
                    if (last > 0) {
                        val ago = (System.currentTimeMillis() / 1000 - last) / 60
                        "Connected • synced ${ago}m ago"
                    } else "Connected • never synced yet"
                }
            }
            syncStatus.text = text
        }
    }

    // ---------------- account ----------------

    private fun changePin() {
        val v = layoutInflater.inflate(R.layout.dialog_pin_change, null)
        val oldPin = v.findViewById<TextInputEditText>(R.id.oldPin)
        val newPin = v.findViewById<TextInputEditText>(R.id.newPin)
        val confirm = v.findViewById<TextInputEditText>(R.id.confirmPin)
        MaterialAlertDialogBuilder(requireContext())
            .setTitle("Change PIN")
            .setView(v)
            .setPositiveButton("Change") { _, _ ->
                val o = oldPin.text?.toString() ?: ""
                val n = newPin.text?.toString() ?: ""
                val c = confirm.text?.toString() ?: ""
                if (n.length != 6 || !n.all { it.isDigit() }) return@setPositiveButton toast("New PIN must be 6 digits.")
                if (n != c) return@setPositiveButton toast("PINs don't match.")
                Ui.bg({
                    RustCore.call(
                        "account.change_pin",
                        JSONObject().put("old_pin", o).put("new_pin", n)
                    )
                }) { res ->
                    toast(if (res.optBoolean("ok", false)) "PIN changed." else Ui.toastError(res))
                }
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun logout() {
        MaterialAlertDialogBuilder(requireContext())
            .setTitle("Log out?")
            .setMessage("You'll need your PIN to get back in. Everything stays on this device.")
            .setPositiveButton("Log out") { _, _ ->
                Ui.bg({ RustCore.call("account.logout") }) {
                    startActivity(Intent(requireContext(), AuthActivity::class.java))
                    requireActivity().finish()
                }
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    // ---------------- strict mode ----------------

    private fun saveStrict(enabled: Boolean? = null) {
        val mode =
            if (view?.findViewById<android.widget.RadioGroup>(R.id.strictModeGroup)
                    ?.checkedRadioButtonId == R.id.modeAlways
            ) "always" else "focus_only"
        val args = JSONObject().put("mode", mode).put("blocklist", JSONArray(blocklist))
        if (enabled != null) args.put("enabled", enabled)
        Ui.bg({ RustCore.call("strict.set", args) }) { s ->
            if (view == null) return@bg
            strictEnabled.isChecked = s.optBoolean("enabled", false)
            blocklistCount.text =
                "${blocklist.size} app${if (blocklist.size == 1) "" else "s"} blocked"
        }
    }

    private fun pickApps() {
        Ui.io {
            val apps = try {
                val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
                requireContext().packageManager.queryIntentActivities(intent, 0)
                    .map {
                        it.activityInfo.packageName to
                            it.loadLabel(requireContext().packageManager).toString()
                    }
                    .distinctBy { it.first }
                    .filter { it.first != requireContext().packageName }
                    .sortedBy { it.second.lowercase() }
            } catch (_: Throwable) {
                emptyList()
            }

            val act = activity ?: return@io
            act.runOnUiThread {
                if (view == null) return@runOnUiThread
                val names = apps.map { it.second }.toTypedArray()
                val checked = BooleanArray(apps.size) { apps[it].first in blocklist }
                MaterialAlertDialogBuilder(requireContext())
                    .setTitle("Block these apps")
                    .setMultiChoiceItems(names, checked) { _, which, sel -> checked[which] = sel }
                    .setPositiveButton("Save") { _, _ ->
                        blocklist.clear()
                        apps.forEachIndexed { i, (pkg, _) -> if (checked[i]) blocklist.add(pkg) }
                        saveStrict()
                    }
                    .setNegativeButton("Cancel", null)
                    .show()
            }
        }
    }

    // ---------------- sync / leaderboard ----------------

    private fun syncNow() {
        Ui.bg({ RustCore.call("sync.status") }) { st ->
            if (view == null) return@bg
            if (!st.optBoolean("configured", false)) {
                toast("Save a server URL first.")
                return@bg
            }
            if (st.optBoolean("authenticated", false)) {
                doSync(null)
            } else {
                promptPin("Enter your PIN to connect this device") { pin -> doSync(pin) }
            }
        }
    }

    private fun doSync(pin: String?) {
        val args = JSONObject()
        if (pin != null) args.put("pin", pin)
        Ui.bg({ RustCore.call("sync.run", args) }) { res ->
            if (view == null) return@bg
            if (res.optBoolean("ok", false)) {
                val merged = res.optLong("merged_tasks", 0)
                toast("Synced ✓${if (merged > 0) " • $merged task(s) merged" else ""}")
            } else {
                toast(Ui.toastError(res))
            }
            refreshSync()
            loadLeaderboard()
        }
    }

    private fun promptPin(title: String, onPin: (String) -> Unit) {
        val v = layoutInflater.inflate(R.layout.dialog_pin_prompt, null)
        val input = v.findViewById<TextInputEditText>(R.id.pinInput)
        MaterialAlertDialogBuilder(requireContext())
            .setTitle(title)
            .setView(v)
            .setPositiveButton("OK") { _, _ -> onPin(input.text?.toString() ?: "") }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun loadLeaderboard() {
        Ui.bg({ RustCore.call("leaderboard.fetch") }) { res ->
            if (view == null) return@bg
            leaderboard.removeAllViews()
            val arr = res.optJSONArray("entries") ?: JSONArray()
            if (arr.length() == 0) {
                val t = TextView(requireContext())
                t.text = "No scores yet. Submit yours to take rank #1."
                t.setTextColor(resources.getColor(R.color.text_secondary, null))
                t.textSize = 14f
                t.setPadding(0, 16, 0, 16)
                leaderboard.addView(t)
                return@bg
            }
            for (i in 0 until arr.length()) {
                val e = arr.getJSONObject(i)
                val row = layoutInflater.inflate(R.layout.item_leaderboard, leaderboard, false)
                row.findViewById<TextView>(R.id.lbRank).text = "#${e.optLong("rank", i + 1L)}"
                row.findViewById<TextView>(R.id.lbName).text = e.optString("name")
                row.findViewById<TextView>(R.id.lbScore).text =
                    "${e.optLong("score", 0)} • Lv${e.optLong("level", 1)}"
                leaderboard.addView(row)
            }
        }
    }

    // ---------------- routines ----------------

    private fun loadRoutines() {
        Ui.bg({ RustCore.call("routines.list") }) { res ->
            if (view == null) return@bg
            routinesContainer.removeAllViews()
            val arr = res.optJSONArray("routines") ?: JSONArray()
            if (arr.length() == 0) {
                val t = TextView(requireContext())
                t.text = "No routines yet."
                t.setTextColor(resources.getColor(R.color.text_secondary, null))
                t.textSize = 14f
                t.setPadding(0, 8, 0, 8)
                routinesContainer.addView(t)
                return@bg
            }
            for (i in 0 until arr.length()) {
                val r = arr.getJSONObject(i)
                val row = layoutInflater.inflate(R.layout.item_routine, routinesContainer, false)
                val template = r.optJSONArray("template") ?: JSONArray()
                row.findViewById<TextView>(R.id.routineName).text = r.optString("name")
                row.findViewById<TextView>(R.id.routineMeta).text =
                    "${template.length()} task${if (template.length() == 1) "" else "s"} per run"
                row.findViewById<MaterialButton>(R.id.runRoutine).setOnClickListener {
                    Ui.bg({
                        RustCore.call("routines.run", JSONObject().put("id", r.optLong("id")))
                    }) { run ->
                        if (run.optBoolean("ok", false)) {
                            toast("${run.optLong("created", 0)} task(s) created ✓")
                            (activity as? MainActivity)?.refreshVisible()
                        } else toast(Ui.toastError(run))
                    }
                }
                row.findViewById<MaterialButton>(R.id.deleteRoutine).setOnClickListener {
                    Ui.bg({
                        RustCore.call("routines.delete", JSONObject().put("id", r.optLong("id")))
                    }) { loadRoutines() }
                }
                routinesContainer.addView(row)
            }
        }
    }

    private fun addRoutine() {
        val v = layoutInflater.inflate(R.layout.dialog_routine, null)
        val nameInput = v.findViewById<TextInputEditText>(R.id.routineName)
        val tasksInput = v.findViewById<TextInputEditText>(R.id.routineTasks)
        MaterialAlertDialogBuilder(requireContext())
            .setTitle("New routine")
            .setView(v)
            .setPositiveButton("Create") { _, _ ->
                val name = nameInput.text?.toString()?.trim() ?: ""
                val lines = (tasksInput.text?.toString() ?: "")
                    .split("\n").map { it.trim() }.filter { it.isNotEmpty() }
                if (name.isEmpty() || lines.isEmpty()) {
                    toast("Give the routine a name and at least one task.")
                    return@setPositiveButton
                }
                val template = JSONArray()
                lines.forEach { title ->
                    template.put(JSONObject().put("title", title).put("priority", 2))
                }
                Ui.bg({
                    RustCore.call(
                        "routines.create",
                        JSONObject().put("name", name).put("template", template)
                    )
                }) { res ->
                    if (res.optBoolean("ok", false)) loadRoutines()
                    else toast(Ui.toastError(res))
                }
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    // ---------------- achievements ----------------

    private fun loadAchievements() {
        Ui.bg({ RustCore.call("gamification.achievements") }) { res ->
            if (view == null) return@bg
            achievementsContainer.removeAllViews()
            val arr = res.optJSONArray("achievements") ?: JSONArray()
            for (i in 0 until arr.length()) {
                val a = arr.getJSONObject(i)
                val row =
                    layoutInflater.inflate(R.layout.item_achievement, achievementsContainer, false)
                val unlocked = a.optBoolean("unlocked", false)
                row.findViewById<TextView>(R.id.achIcon).text = if (unlocked) "🏅" else "🔒"
                row.findViewById<TextView>(R.id.achTitle).text = a.optString("title")
                row.findViewById<TextView>(R.id.achDesc).text =
                    if (unlocked) "Unlocked ✓" else a.optString("desc")
                row.alpha = if (unlocked) 1f else 0.55f
                achievementsContainer.addView(row)
            }
        }
    }

    private fun toast(msg: String) {
        android.widget.Toast.makeText(requireContext(), msg, android.widget.Toast.LENGTH_SHORT)
            .show()
    }
}
