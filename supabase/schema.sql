-- ============================================================
-- White — skema Supabase
-- Jalankan sekali di Supabase SQL Editor (Dashboard → SQL Editor).
-- ============================================================
-- RLS diaktifkan TANPA policy, jadi tidak ada yang bisa menyentuh
-- tabel ini dari luar kecuali service role yang dipakai fungsi
-- Vercel di folder /api. Kunci service tidak pernah dikirim ke browser.

-- pengguna: verifier Argon2 hasil turunan PIN (PIN itu sendiri tidak pernah dikirim)
create table if not exists white_users (
  username   text primary key check (char_length(username) between 1 and 24),
  salt       text not null,
  verifier   text not null,
  nonce      text not null default '',
  updated_at timestamptz not null default now()
);

-- token sesi hasil challenge-response HMAC-SHA256
create table if not exists white_tokens (
  token      text primary key,
  username   text not null,
  created_at timestamptz not null default now()
);
create index if not exists white_tokens_username_idx on white_tokens (username);

-- salinan state yang disinkronkan (tugas, sesi fokus, pelanggaran)
create table if not exists white_state (
  username   text primary key,
  state      jsonb not null default '{}'::jsonb,
  updated_at timestamptz not null default now()
);

-- papan peringkat global
create table if not exists white_leaderboard (
  name       text primary key check (char_length(name) between 1 and 24),
  score      bigint not null default 0,
  level      bigint not null default 1,
  streak     bigint not null default 0,
  xp         bigint not null default 0,
  updated_at timestamptz not null default now()
);

-- kunci semua tabel: tanpa policy berarti akses publik ditolak
alter table white_users       enable row level security;
alter table white_tokens      enable row level security;
alter table white_state       enable row level security;
alter table white_leaderboard enable row level security;
