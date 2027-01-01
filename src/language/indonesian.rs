//! The only file with text that is not English: what Mandor writes in Indonesian.

mod errors;
mod failures;
mod files;
mod frame;
mod github;
mod inbox;
mod popups;
mod remote;
mod same;

/// English as in the code, and Indonesian. `{}` marks places for values, in the same order.
pub const PHONE: &[(&str, &str)] = &[
    ("Question {} of {}", "Pertanyaan {} dari {}"),
    // Buttons.
    ("APPROVE", "SETUJU"),
    ("REJECT", "TOLAK"),
    ("START", "MULAI"),
    ("REVISE", "UBAH"),
    ("BACK", "KEMBALI"),
    ("NEXT", "LANJUT"),
    ("SEND", "KIRIM"),
    ("TYPE ANSWER", "KETIK JAWABAN"),
    // Proposals.
    ("new worker", "worker baru"),
    ("create git", "buat git"),
    ("worker for a PR", "worker untuk PR"),
    ("switch account", "ganti akun"),
    ("check before commits", "pemeriksaan sebelum commit"),
    ("add a command", "tambah perintah"),
    ("remove a command", "hapus perintah"),
    ("run a command", "jalankan perintah"),
    ("merge base branch", "gabungkan branch dasar"),
    ("new PR", "PR baru"),
    ("new issue", "isu baru"),
    ("commits", "commit"),
    ("edit issue", "ubah isu"),
    ("edit PR", "ubah PR"),
    ("issue comment", "komentar isu"),
    ("PR comment", "komentar PR"),
    ("close issue", "tutup isu"),
    ("close PR", "tutup PR"),
    ("reopen issue", "buka lagi isu"),
    ("reopen PR", "buka lagi PR"),
    ("make PR a draft", "jadikan PR draf"),
    ("PR ready for review", "PR siap ditinjau"),
    ("PR review", "tinjauan PR"),
    ("run failed CI again", "jalankan ulang CI yang gagal"),
    ("new release", "rilis baru"),
    (
        "Branch {} from {}, account {}",
        "Branch {} dari {}, akun {}",
    ),
    ("Runs:", "Menjalankan:"),
    (
        "It runs outside the sandbox, with all your rights.",
        "Berjalan di luar sandbox, dengan semua hak aksesmu.",
    ),
    (
        "It starts right after you approve it.",
        "Langsung berjalan setelah kamu setujui.",
    ),
    (
        "Every start by a leader needs your approval.",
        "Setiap kali leader menjalankannya, kamu dimintai izin lagi.",
    ),
    (
        "Leaders may then start it again without asking.",
        "Setelah ini leader boleh menjalankannya lagi tanpa bertanya.",
    ),
    ("Too long for the phone.", "Terlalu panjang untuk HP."),
    ("Approve it on the computer.", "Setujui di komputer."),
    (
        "To do it here, turn on COMMANDS in [PHONE].",
        "Supaya bisa di sini, nyalakan PERINTAH di [HP].",
    ),
    // Plans.
    ("PLAN", "RENCANA"),
    ("Start it on the computer.", "Mulai di komputer."),
    (
        "The leader is not ready. Look at the computer.",
        "Leader belum siap. Lihat di komputer.",
    ),
    (
        "{} did not get your answer. Look at the computer.",
        "{} belum menerima jawabanmu. Lihat di komputer.",
    ),
    (
        "Reply to this message with what to change.",
        "Balas pesan ini dengan apa yang perlu diubah.",
    ),
    ("Started.", "Dimulai."),
    // Questions.
    ("question {} of {}", "pertanyaan {} dari {}"),
    ("your answers", "jawabanmu"),
    ("Your own answer: {}", "Jawabanmu sendiri: {}"),
    (
        "Pick one or more, then NEXT.",
        "Pilih satu atau lebih, lalu LANJUT.",
    ),
    (
        "Reply to this message with your own answer.",
        "Balas pesan ini dengan jawabanmu sendiri.",
    ),
    (
        "Pick at least one, or reply with your own answer.",
        "Pilih minimal satu, atau balas dengan jawabanmu sendiri.",
    ),
    ("Sent to Claude.", "Terkirim ke Claude."),
    // Decisions.
    ("Approved.", "Disetujui."),
    ("Rejected.", "Ditolak."),
    ("Decided on the computer.", "Sudah diputuskan di komputer."),
    (
        "This is not waiting any more.",
        "Ini sudah tidak menunggu lagi.",
    ),
    (
        "Only the person who connected this group can decide.",
        "Hanya orang yang menyambungkan grup ini yang bisa memutuskan.",
    ),
    (
        "Decide the earlier one of this worker first.",
        "Putuskan dulu usulan sebelumnya dari worker ini.",
    ),
    (
        "A part of this did not arrive. Decide it on the computer.",
        "Sebagian isinya tidak terkirim. Putuskan di komputer.",
    ),
    // News.
    ("1 approval waiting", "1 persetujuan menunggu"),
    ("{} approvals waiting", "{} persetujuan menunggu"),
    ("1 question waiting", "1 pertanyaan menunggu"),
    ("{} questions waiting", "{} pertanyaan menunggu"),
    ("1 plan waiting", "1 rencana menunggu"),
    ("{} plans waiting", "{} rencana menunggu"),
    ("1 leader finished", "1 leader selesai"),
    ("{} leaders finished", "{} leader selesai"),
    ("Decide it on the computer.", "Putuskan di komputer."),
    (
        "Decide it on the computer, or turn on BUTTONS in [PHONE].",
        "Putuskan di komputer, atau nyalakan TOMBOL di [HP].",
    ),
    (
        "The vault locks in {} minutes, and something still waits for you.",
        "Brankas terkunci dalam {} menit, dan masih ada yang menunggumu.",
    ),
    (
        "{} failed. Look at it on the computer.",
        "{} gagal. Lihat di komputer.",
    ),
];

/// Errors, with `{}` for what is filled in. Only used when they are shown.
pub const ERRORS: [&[(&str, &str)]; 2] = [errors::TEXTS, failures::TEXTS];

pub const ALL: [&[(&str, &str)]; 8] = [
    PHONE,
    same::TEXTS,
    frame::TEXTS,
    popups::TEXTS,
    files::TEXTS,
    inbox::TEXTS,
    github::TEXTS,
    remote::TEXTS,
];
