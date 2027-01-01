//! Popups about sessions, workers, leaders, accounts, and limits.

pub const TEXTS: &[(&str, &str)] = &[
    (" stopped", " berhenti"),
    ("Notifications are on.", "Notifikasi menyala."),
    (" Close session? ", " Tutup sesi? "),
    (" Close {}? ", " Tutup {}? "),
    ("It has already stopped.", "Sesi ini sudah berhenti."),
    (
        "Claude is still working and will be cut off.",
        "Claude masih bekerja dan akan terhenti.",
    ),
    ("Its conversation is saved.", "Percakapannya tersimpan."),
    (
        "Open it again from PAST LEADERS.",
        "Buka lagi dari LEADER LAMA.",
    ),
    (
        "Workers that keep running: {}.",
        "Worker yang tetap berjalan: {}.",
    ),
    (
        "It reads their results once it is open again.",
        "Hasil mereka dibaca setelah leader ini dibuka lagi.",
    ),
    (
        "Open it again below its leader, or with [F7 WORKER].",
        "Buka lagi di bawah leadernya, atau dengan [F7 WORKER].",
    ),
    (
        "Its commands that stop too: {}.",
        "Perintahnya yang ikut berhenti: {}.",
    ),
    (
        "Its terminals that keep running: {}.",
        "Terminalnya yang tetap berjalan: {}.",
    ),
    (" Delete worker {}? ", " Hapus worker {}? "),
    (" Delete {}? ", " Hapus {}? "),
    (" Remove command {}? ", " Hapus perintah {}? "),
    (
        "{}\n\nOnly the command is removed, no files.",
        "{}\n\nHanya perintahnya yang dihapus, bukan file.",
    ),
    (" Quit Mandor? ", " Keluar dari Mandor? "),
    ("Running sessions: {}.", "Sesi yang berjalan: {}."),
    ("\nOpen terminals: {}.", "\nTerminal yang terbuka: {}."),
    (
        "\nA git command is still running.",
        "\nPerintah git masih berjalan.",
    ),
    (
        "\nUnsaved files: {}, kept for next time.",
        "\nFile belum disimpan: {}, disimpan untuk nanti.",
    ),
    (
        "\nQUIT stops everything and locks the vault.",
        "\nKELUAR menghentikan semuanya dan mengunci brankas.",
    ),
    (
        "\nQUIT stops everything.",
        "\nKELUAR menghentikan semuanya.",
    ),
    (
        "\nDETACH keeps it working. Type mandor to come back.",
        "\nLEPAS membiarkannya bekerja. Ketik mandor untuk kembali.",
    ),
    (
        "Its Claude conversations are deleted too.\nThis cannot be undone.",
        "Percakapan Claude-nya ikut dihapus.\nIni tidak bisa dibatalkan.",
    ),
    (
        "\nUnsaved files that will be LOST: {}.",
        "\nFile belum disimpan yang akan HILANG: {}.",
    ),
    (
        "A program is still running in it and will be stopped.",
        "Masih ada program berjalan di dalamnya dan akan dihentikan.",
    ),
    (" Close this terminal? ", " Tutup terminal ini? "),
    (
        "The worker is still running and will be stopped. ",
        "Worker masih berjalan dan akan dihentikan. ",
    ),
    (
        "Uncommitted files that will be LOST: {}. ",
        "File belum di-commit yang akan HILANG: {}. ",
    ),
    (
        "Unsaved files that will be LOST: {}. ",
        "File belum disimpan yang akan HILANG: {}. ",
    ),
    (
        "Unpushed commits: {}, kept on branch {}.",
        "Commit belum di-push: {}, disimpan di branch {}.",
    ),
    (
        "All work is already saved elsewhere.",
        "Semua pekerjaannya sudah tersimpan di tempat lain.",
    ),
    (
        "\nIts Claude conversation is deleted too.",
        "\nPercakapan Claude-nya ikut dihapus.",
    ),
    (
        "\nIts commands under RUN are removed too: {}.",
        "\nPerintahnya di PERINTAH ikut dihapus: {}.",
    ),
    (
        "Kept, because of unpushed commits: {}.",
        "Disimpan, karena ada commit yang belum di-push: {}.",
    ),
    ("clean", "bersih"),
    ("{} uncommitted", "{} belum di-commit"),
    ("{} unpushed", "{} belum di-push"),
    (" No workers yet.", " Belum ada worker."),
    (" Workers ({}) ", " Worker ({}) "),
    ("checking...", "memeriksa..."),
    (
        "click or Enter: open   x: delete",
        "klik atau Enter: buka   x: hapus",
    ),
    (" Rename session ", " Ubah nama sesi "),
    (
        "Empty: back to its first name. Its folder stays the same.",
        "Kosong: kembali ke nama awal. Foldernya tetap sama.",
    ),
    ("Name: {}█", "Nama: {}█"),
    ("[Y MOVE]", "[Y PINDAHKAN]"),
    ("[Y MOVE {}]", "[Y PINDAHKAN {}]"),
    ("already there", "sudah di sana"),
    (
        "not checked for its project",
        "tidak dicentang untuk projeknya",
    ),
    ("{} stays: {}.", "{} tetap: {}."),
    (
        "!! Stopped halfway, then asked to continue: {}.",
        "!! Dihentikan di tengah jalan, lalu diminta melanjutkan: {}.",
    ),
    (
        "!! Unsent text in an input box is lost.",
        "!! Teks yang belum terkirim di kotak ketik akan hilang.",
    ),
    (
        "Claude then asks on each screen: pick \"Copy to ... and continue\", not Exit. A long conversation uses much of the new limit.",
        "Setelah itu Claude bertanya di tiap layar: pilih \"Copy to ... and continue\", bukan Exit. Percakapan panjang memakai banyak limit akun baru.",
    ),
    ("{} now uses {}", "{} sekarang memakai {}"),
    ("  now", "  sekarang"),
    (
        "{} Also move its workers ({})",
        "{} Pindahkan juga workernya ({})",
    ),
    ("    and {} more", "    dan {} lagi"),
    (" Move to another account ", " Pindah ke akun lain "),
    (" Accounts for workers ", " Akun untuk worker "),
    (
        "Workers that already use an account keep it. The leader reads the project notes of a new account once it is opened again.",
        "Worker tetap memakai akunnya yang sekarang. Catatan projek dari akun baru dibaca leader setelah dibuka lagi.",
    ),
    (
        "!! {} is not checked for project {}.",
        "!! {} tidak dicentang untuk projek {}.",
    ),
    (
        "No other account is checked for this project.",
        "Tidak ada akun lain yang dicentang untuk projek ini.",
    ),
    (
        "Pick another one, or approve to keep it.",
        "Pilih yang lain, atau setujui saja.",
    ),
    (
        "!! {} has used {}% of its {} limit, resets in {}.",
        "!! {} sudah memakai {}% dari limit {}, direset dalam {}.",
    ),
    (" LIMITS ", " LIMIT "),
    (" Limits ", " Limit "),
    ("  resets in {}", "  direset dalam {}"),
    ("no data yet", "belum ada data"),
    ("updated {}", "diperbarui {}"),
    (
        "Estimated cost per open session",
        "Perkiraan biaya per sesi yang terbuka",
    ),
    (
        "Numbers arrive when an account answers in Mandor. Use outside Mandor shows up after that. Cost is Claude Code's estimate, not a bill.",
        "Angka muncul setelah akunnya menjawab di Mandor, termasuk pemakaian di luar Mandor. Biaya adalah perkiraan Claude Code, bukan tagihan.",
    ),
    (
        "LANGUAGE is for the screen, messages on the phone, and answers of Claude in sessions opened from now on. AUTO: English, and Claude follows your chat.",
        "BAHASA berlaku untuk layar, pesan di HP, dan jawaban Claude di sesi yang dibuka mulai sekarang. AUTO: bahasa Inggris, dan Claude mengikuti obrolanmu.",
    ),
    (" New leader ", " Leader baru "),
    ("Name", "Nama"),
    ("Leader account, limit used", "Akun leader, limit terpakai"),
    (
        "None yet. In a terminal: CLAUDE_CONFIG_DIR=~/.claude-<name> claude",
        "Belum ada. Di terminal: CLAUDE_CONFIG_DIR=~/.claude-<nama> claude",
    ),
    ("Projects", "Projek"),
    ("Worker accounts", "Akun worker"),
    (
        "None yet. Add a folder below.",
        "Belum ada. Tambah folder di bawah.",
    ),
    (
        "{} of {}, scroll for more",
        "{} dari {}, gulir untuk lainnya",
    ),
    ("Max workers at once", "Maks worker sekaligus"),
    (
        "Claude will trust these projects: their settings may run commands.",
        "Claude memercayai projek ini: setelannya bisa menjalankan perintah.",
    ),
    (
        "No accounts yet. Log in to one in a terminal first.",
        "Belum ada akun. Login dulu di terminal.",
    ),
    (
        "Check at least one project.",
        "Centang minimal satu projek.",
    ),
    ("Folder not found: {}", "Folder tidak ditemukan: {}"),
    ("Pick a worker account for {}", "Pilih akun worker untuk {}"),
    (
        " Add project: open its folder, then PICK ",
        " Tambah projek: buka foldernya, lalu PILIH ",
    ),
    ("Find: {}", "Cari: {}"),
];
