package com.focusforge.app

import android.content.Intent
import android.os.Bundle
import android.view.View
import android.widget.ProgressBar
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import com.google.android.material.button.MaterialButton
import com.google.android.material.textfield.TextInputEditText
import com.google.android.material.textfield.TextInputLayout
import org.json.JSONObject

/**
 * First screen: create a username + 6-digit PIN account, or unlock an
 * existing one. All hashing/verification happens inside the Rust core.
 */
class AuthActivity : AppCompatActivity() {

    private lateinit var title: TextView
    private lateinit var subtitle: TextView
    private lateinit var usernameLayout: TextInputLayout
    private lateinit var username: TextInputEditText
    private lateinit var pinLayout: TextInputLayout
    private lateinit var pin: TextInputEditText
    private lateinit var pinConfirmLayout: TextInputLayout
    private lateinit var pinConfirm: TextInputEditText
    private lateinit var error: TextView
    private lateinit var submit: MaterialButton
    private lateinit var progress: ProgressBar
    private lateinit var lockHint: TextView

    private var creating = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_auth)

        title = findViewById(R.id.title)
        subtitle = findViewById(R.id.subtitle)
        usernameLayout = findViewById(R.id.usernameLayout)
        username = findViewById(R.id.username)
        pinLayout = findViewById(R.id.pinLayout)
        pin = findViewById(R.id.pin)
        pinConfirmLayout = findViewById(R.id.pinConfirmLayout)
        pinConfirm = findViewById(R.id.pinConfirm)
        error = findViewById(R.id.error)
        submit = findViewById(R.id.submit)
        progress = findViewById(R.id.progress)
        lockHint = findViewById(R.id.lockHint)

        submit.setOnClickListener { onSubmit() }

        Ui.bg({ RustCore.call("account.status") }) { res ->
            if (isFinishing) return@bg
            creating = !res.optBoolean("created", false)
            renderMode()
            // Already unlocked (session persisted from a previous run)? Skip straight in.
            if (res.optBoolean("unlocked", false)) goHome()
        }
    }

    private fun renderMode() {
        if (creating) {
            title.setText(R.string.create_title)
            subtitle.setText(R.string.create_subtitle)
            submit.setText(R.string.btn_create)
            pinConfirmLayout.visibility = View.VISIBLE
            lockHint.text = "Your PIN stays on this device and is never stored as plain text."
        } else {
            title.setText(R.string.login_title)
            subtitle.setText(R.string.login_subtitle)
            submit.setText(R.string.btn_unlock)
            pinConfirmLayout.visibility = View.GONE
            lockHint.text = "Locked for your privacy. Enter your PIN to continue."
        }
    }

    private fun onSubmit() {
        error.visibility = View.GONE
        val user = username.text?.toString()?.trim() ?: ""
        val pinVal = pin.text?.toString() ?: ""
        val confirm = pinConfirm.text?.toString() ?: ""

        if (user.isEmpty()) return showError("Please enter a username.")
        if (pinVal.length != 6 || !pinVal.all { it.isDigit() }) return showError("PIN must be exactly 6 digits.")
        if (creating) {
            if (pinVal != confirm) return showError("PINs don't match.")
        }

        setLoading(true)
        val method = if (creating) "account.create" else "account.login"
        Ui.bg({
            RustCore.call(method, JSONObject().put("username", user).put("pin", pinVal))
        }) { res ->
            if (isFinishing) return@bg
            setLoading(false)
            if (res.optBoolean("ok", false)) {
                App.unlocked = true
                goHome()
            } else {
                showError(Ui.toastError(res))
            }
        }
    }

    private fun goHome() {
        // Arm reminders + monitoring before showing the dashboard.
        NotifHelper.scheduleTaskReminders(this)
        startService(Intent(this, MonitorService::class.java))
        startActivity(Intent(this, MainActivity::class.java))
        finish()
    }

    private fun showError(msg: String) {
        error.text = msg
        error.visibility = View.VISIBLE
    }

    private fun setLoading(loading: Boolean) {
        submit.isEnabled = !loading
        progress.visibility = if (loading) View.VISIBLE else View.GONE
    }
}
