//! Errors of files, git, PRs, and other computers.

pub const TEXTS: &[(&str, &str)] = &[
    (
        "cannot read the unsaved files",
        "file yang belum disimpan tidak bisa dibaca",
    ),
    (
        "unsaved files are damaged, moved to {}",
        "file yang belum disimpan rusak, dipindah ke {}",
    ),
    (
        "no folder for unsaved files",
        "tidak ada folder untuk file yang belum disimpan",
    ),
    (
        "cannot keep the unsaved files",
        "file yang belum disimpan tidak bisa dijaga",
    ),
    (
        "cannot delete the unsaved files",
        "file yang belum disimpan tidak bisa dihapus",
    ),
    ("this file no longer exists", "file ini sudah tidak ada"),
    (
        "this file is a link to outside the project",
        "file ini adalah link ke luar projek",
    ),
    ("this is not a regular file", "ini bukan file biasa"),
    (
        "this file is too large to show: {} KB",
        "file ini terlalu besar untuk ditampilkan: {} KB",
    ),
    ("this is a binary file", "ini file biner"),
    (
        "this is a link to another kind of file",
        "ini link ke jenis file lain",
    ),
    (
        "images and PDFs can only be opened on a Mac",
        "gambar dan PDF hanya bisa dibuka di Mac",
    ),
    ("this file has no folder", "file ini tidak punya folder"),
    ("this file has no name", "file ini tidak punya nama"),
    (
        "cannot read the file on disk",
        "file di disk tidak bisa dibaca",
    ),
    ("cannot save this file", "file ini tidak bisa disimpan"),
    ("type a file name", "ketik nama file"),
    (
        "use a full path instead of \"..\"",
        "pakai path lengkap, bukan \"..\"",
    ),
    ("no file name", "tidak ada nama file"),
    ("this name is already used", "nama ini sudah dipakai"),
    ("cannot create this file", "file ini tidak bisa dibuat"),
    (
        "cannot read the answer from gh",
        "jawaban dari gh tidak bisa dibaca",
    ),
    (
        "GitHub is still checking for conflicts. Try again in a moment.",
        "GitHub masih memeriksa konflik. Coba lagi sebentar lagi.",
    ),
    ("This PR is no longer open.", "PR ini sudah tidak terbuka."),
    ("This PR is still a draft.", "PR ini masih draft."),
    (
        "This PR has conflicts with {}.",
        "PR ini konflik dengan {}.",
    ),
    (
        "CI failed. Use [FIX] to plan a fix.",
        "CI gagal. Pakai [BENAHI] untuk merencanakan perbaikan.",
    ),
    ("CI is still running.", "CI masih berjalan."),
    (
        "The repository rules do not allow merging this PR yet.",
        "Aturan repo belum mengizinkan PR ini di-merge.",
    ),
    (
        "This PR has changed since you opened this dialog. Check it again.",
        "PR ini berubah sejak kamu membuka dialog ini. Periksa lagi.",
    ),
    ("branch {} does not exist", "branch {} tidak ada"),
    (
        "{} has {} commits that are only here and {} that are only on GitHub. PULL it first in the GIT tab.",
        "{} punya {} commit yang hanya ada di sini dan {} yang hanya ada di GitHub. PULL dulu di tab GIT.",
    ),
    (
        "Pick two different branches.",
        "Pilih dua branch yang berbeda.",
    ),
    (
        "branch {} is not on GitHub",
        "branch {} tidak ada di GitHub",
    ),
    (
        "{} has no commits that are not in {} yet.",
        "Semua commit {} sudah ada di {}.",
    ),
    (
        "{} and {} have no history in common",
        "{} dan {} tidak punya riwayat yang sama",
    ),
    ("cannot read the PR number", "nomor PR tidak bisa dibaca"),
    (
        "this branch is not on the remote yet, PUSH it first",
        "branch ini belum ada di remote, PUSH dulu",
    ),
    ("unknown remote", "remote tidak dikenal"),
    (
        "this branch name is not supported",
        "nama branch ini tidak didukung",
    ),
    (
        "nothing was reset, because the stash failed",
        "tidak ada yang di-reset, karena stash gagal",
    ),
    (
        "\"{}\" cannot be used as a name",
        "\"{}\" tidak bisa dipakai sebagai nama",
    ),
    (
        "finish the {} in a terminal, or ABORT it",
        "selesaikan {} di terminal, atau BATALKAN",
    ),
    (
        "{} still has conflict marks",
        "{} masih punya tanda konflik",
    ),
    (
        "no free name in the trash",
        "tidak ada nama kosong di tempat sampah",
    ),
    ("invalid file name", "nama file tidak valid"),
    (
        "cannot move {} to the trash",
        "{} tidak bisa dipindah ke tempat sampah",
    ),
    ("invalid limits", "limit tidak valid"),
    ("cannot save the limits", "limit tidak bisa disimpan"),
    (
        "cannot save the phone settings",
        "setelan HP tidak bisa disimpan",
    ),
    (
        "this is not a bot token, it looks like 123456:ABC-DEF…",
        "ini bukan token bot, contohnya 123456:ABC-DEF…",
    ),
    (
        "type an SSH address, for example ana@192.168.1.20",
        "ketik alamat SSH, misalnya ana@192.168.1.20",
    ),
    (
        "which site? For example 192.168.1.5:8000",
        "situs yang mana? Misalnya 192.168.1.5:8000",
    ),
    ("{} is not shared", "{} tidak dibagikan"),
    (
        "cannot connect to {}. {}",
        "tidak bisa tersambung ke {}. {}",
    ),
    (
        "Mandor does not run there yet. Install it there with:\n{}",
        "Mandor belum ada di sana. Pasang di sana dengan:\n{}",
    ),
    ("{} was not locked. {}", "{} tidak terkunci. {}"),
    (
        "open a new terminal window yourself, and type there: mandor remote",
        "buka sendiri jendela terminal baru, lalu ketik di sana: mandor remote",
    ),
    (
        "the other computer did not say that it opened this file, try again",
        "komputer lain tidak mengabari bahwa file ini terbuka, coba lagi",
    ),
    ("{} is not a site", "{} bukan situs"),
    (
        "type a site with its port, for example 192.168.1.5:8000",
        "ketik situs dengan port-nya, misalnya 192.168.1.5:8000",
    ),
    (
        "cannot listen for {}",
        "tidak bisa menerima sambungan untuk {}",
    ),
    ("this is not an image or PDF", "ini bukan gambar atau PDF"),
    (
        "this file is too large to send: {} MB",
        "file ini terlalu besar untuk dikirim: {} MB",
    ),
    (
        "images and PDFs open on a Mac that shows this Mandor with: mandor remote",
        "gambar dan PDF terbuka di Mac yang menampilkan Mandor ini dengan: mandor remote",
    ),
    ("the file did not arrive", "filenya tidak sampai"),
    (
        "the connection was lost before the whole file arrived",
        "sambungan terputus sebelum filenya sampai utuh",
    ),
    ("{} is damaged", "{} rusak"),
    ("cannot read {}", "{} tidak bisa dibaca"),
    ("cannot save {}", "{} tidak bisa disimpan"),
    ("cannot copy {}", "{} tidak bisa disalin"),
];
