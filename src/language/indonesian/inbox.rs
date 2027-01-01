//! The Inbox and the texts of proposals.

pub const TEXTS: &[(&str, &str)] = &[
    ("\n━━ {} of {} ━━\n{}\n", "\n━━ {} dari {} ━━\n{}\n"),
    (" INBOX ", " KOTAK MASUK "),
    (" INBOX ({}) ", " KOTAK MASUK ({}) "),
    (" Questions and approvals", " Pertanyaan dan usulan"),
    (" appear here.", " muncul di sini."),
    (" +{} more", " +{} lagi"),
    (" Inbox ({}): {} ", " Kotak masuk ({}): {} "),
    (" Inbox: {} waiting ", " Kotak masuk: {} menunggu "),
    ("[Y APPROVE]", "[Y SETUJU]"),
    ("[Y APPROVE {}]", "[Y SETUJU {}]"),
    ("[R REJECT]", "[R TOLAK]"),
    ("[Y CREATE GIT]", "[Y BUAT GIT]"),
    ("[A APPROVE ALL]", "[A SETUJU SEMUA]"),
    ("[A NEXT]", "[A BERIKUT]"),
    ("[M MORE]", "[M LAGI]"),
    (
        "No APPROVE ALL: it needs two that fit. New workers, runs, pushes, and PRs are decided one by one.",
        "SETUJU SEMUA perlu dua usulan yang cocok. Worker baru, perintah, push, dan PR diputuskan satu per satu.",
    ),
    (" Approve these {}? ", " Setujui {} ini? "),
    (
        "\nNot included, to decide one by one: {}.\n",
        "\nTidak termasuk, diputuskan satu per satu: {}.\n",
    ),
    ("question", "pertanyaan"),
    ("notice", "kabar"),
    ("Base branch", "Branch dasar"),
    (
        "Base branch, also the PR target",
        "Branch dasar, juga tujuan PR",
    ),
    ("Account", "Akun"),
    ("Project  {}\nLeader   {}", "Projek   {}\nLeader   {}"),
    (
        "Project  {}\nWorker   {}\nLeader   {}",
        "Projek   {}\nWorker   {}\nLeader   {}",
    ),
    (
        "Worker   {}, account {}\nProject  {}\nBranch   {} from {}\nLeader   {}",
        "Worker   {}, akun {}\nProjek   {}\nBranch   {} dari {}\nLeader   {}",
    ),
    ("{} done for {}", "{} selesai untuk {}"),
    ("{} failed for {}", "{} gagal untuk {}"),
    (
        "!! No remote: push and PR are not available.",
        "!! Tidak ada remote: push dan PR tidak tersedia.",
    ),
    (
        "!! The leader suggested {}, but that branch does not exist.",
        "!! Leader menyarankan {}, tapi branch itu tidak ada.",
    ),
    ("Suggested by the leader: {}.", "Saran leader: {}."),
    ("Check    {} · passed · {}s", "Cek      {} · lolos · {}d"),
    (
        "\n!! The check ran on the whole folder. The proposal holds only part of it.",
        "\n!! Pemeriksaan berjalan di seluruh folder. Usulan ini hanya sebagiannya.",
    ),
    (
        "!! No check is set for this project.",
        "!! Projek ini belum punya pemeriksaan.",
    ),
    (
        "!! The leader skipped the check ({}).",
        "!! Leader melewati pemeriksaan ({}).",
    ),
    (
        "\n!! Files changed while the check was running.",
        "\n!! Ada file berubah saat pemeriksaan berjalan.",
    ),
    ("none", "tidak ada"),
    (
        "Run this before every commit in this project:\n\n    {}\n\nA commit goes to the Inbox only if it passes. It runs in the worker's folder, can only write there, and has no internet.\n\nCurrent check: {}",
        "Jalankan ini sebelum setiap commit di projek ini:\n\n    {}\n\nCommit hanya masuk ke Kotak masuk kalau lolos. Berjalan di folder worker, hanya bisa menulis di sana, dan tanpa internet.\n\nPemeriksaan sekarang: {}",
    ),
    (
        "!! Stop checking commits in this project.\n\nCurrent check: {}",
        "!! Berhenti memeriksa commit di projek ini.\n\nPemeriksaan sekarang: {}",
    ),
    (
        "Run this now in the project folder:\n\n    {}\n\n!! It runs outside the sandbox, with all your rights and internet, as in your own terminal.",
        "Jalankan ini sekarang di folder projek:\n\n    {}\n\n!! Berjalan di luar sandbox, dengan semua hak aksesmu dan internet, seperti di terminalmu sendiri.",
    ),
    (
        " It is removed when you delete the worker {}.",
        " Dihapus saat kamu menghapus worker {}.",
    ),
    (
        "Leaders of this project may then start and stop it without asking again.",
        "Setelah ini leader projek ini boleh memulai dan menghentikannya tanpa bertanya lagi.",
    ),
    (
        "It keeps running until it is stopped.",
        "Terus berjalan sampai dihentikan.",
    ),
    ("It ends by itself.", "Selesai dengan sendirinya."),
    ("It replaces: {}\n\n", "Menggantikan: {}\n\n"),
    (
        "Add this command to the project, as \"{}\":\n\n    {}\n\n{}{} {}{}\n\n!! It runs outside the sandbox, with all your rights and internet, as in your own terminal.\n!! The leader can read everything it prints.",
        "Tambahkan perintah ini ke projek, sebagai \"{}\":\n\n    {}\n\n{}{} {}{}\n\n!! Berjalan di luar sandbox, dengan semua hak aksesmu dan internet, seperti di terminalmu sendiri.\n!! Leader bisa membaca semua keluarannya.",
    ),
    (
        "Remove the command \"{}\" from the project:\n\n    {}",
        "Hapus perintah \"{}\" dari projek:\n\n    {}",
    ),
    ("PR #{} by {}: {}", "PR #{} oleh {}: {}"),
    (
        "\n!! This PR belongs to {}. Pushes you approve later go to their branch.",
        "\n!! PR ini milik {}. Push yang kamu setujui nanti masuk ke branch-nya.",
    ),
    (
        "!! {} stopped because account {} reached its limit.\n\n",
        "!! {} berhenti karena akun {} mencapai limitnya.\n\n",
    ),
    (
        "If you approve:\n- The session stops and opens again on the account chosen above.\n- Its whole conversation is sent through that account from then on.\n- Claude asks you to confirm on its screen: \"Copy to ... and continue\", then \"Continue\". Its first choice is Exit, so do not just press Enter. It may ask to trust the folder first.\n- Mandor then asks it to continue where it left off.\n",
        "Kalau kamu setujui:\n- Sesinya berhenti dan dibuka lagi di akun yang dipilih di atas.\n- Sejak itu seluruh percakapannya dikirim lewat akun tersebut.\n- Claude meminta konfirmasi di layarnya: \"Copy to ... and continue\", lalu \"Continue\". Pilihan pertamanya Exit, jadi jangan langsung tekan Enter. Mungkin ditanya dulu apakah foldernya dipercaya.\n- Lalu Mandor memintanya melanjutkan pekerjaan terakhir.\n",
    ),
    (
        "- It can still read the project memory of {}, but not change it.\n- New memories are saved on the new account.\n",
        "- Memori projek dari {} masih bisa dibaca, tapi tidak bisa diubah.\n- Memori baru disimpan di akun baru.\n",
    ),
    (
        "\nThe old conversation stays on {}.",
        "\nPercakapan lama tetap ada di {}.",
    ),
    (
        "Commits made earlier are sent too:\n{}",
        "Commit yang dibuat sebelumnya ikut dikirim:\n{}",
    ),
    (
        "\n!! Some changes are not part of this and stay uncommitted.\n",
        "\n!! Sebagian perubahan tidak termasuk dan tetap belum di-commit.\n",
    ),
    ("\nNew PR into {}: {}\n{}\n", "\nPR baru ke {}: {}\n{}\n"),
    (
        "Merge {} commits from origin/{} into {}.\n\n{}\n",
        "Merge {} commit dari origin/{} ke {}.\n\n{}\n",
    ),
    (
        "Push to origin/{}{}, up to date with origin/{}.",
        "Push ke origin/{}{}, sudah sama dengan origin/{} terbaru.",
    ),
    (
        "\n!! Some changes are uncommitted and will not be pushed.\n",
        "\n!! Sebagian perubahan belum di-commit dan tidak ikut di-push.\n",
    ),
    (
        "!! Not saved, because they have their own git:",
        "!! Tidak disimpan, karena punya git sendiri:",
    ),
    (
        "!! Not saved, because they may hold secrets or can be made again:",
        "!! Tidak disimpan, karena mungkin berisi rahasia atau bisa dibuat lagi:",
    ),
    ("Create git here", "Buat git di sini"),
    ("Make its first commit", "Buat commit pertamanya"),
    (
        "The git in this folder is still empty",
        "Git di folder ini masih kosong",
    ),
    ("This folder has no git", "Folder ini tidak punya git"),
    ("\n  and {} more", "\n  dan {} lagi"),
    ("less than 1 MB", "kurang dari 1 MB"),
    (
        "{}, so workers cannot use it.\n\n{}? {} ({}) will be saved in the first commit.\nOnly on this laptop: nothing is uploaded, and your files do not change.",
        "{}, jadi worker tidak bisa memakainya.\n\n{}? {} ({}) akan disimpan di commit pertama.\nHanya di laptop ini: tidak ada yang diunggah, dan file-mu tidak berubah.",
    ),
    ("The leader finished answering.", "Leader selesai menjawab."),
    ("Waiting for your answer: {}.", "Menunggu jawabanmu: {}."),
    (
        "{} proposals need your approval.",
        "{} usulan perlu persetujuanmu.",
    ),
    ("{}: {} needs your approval.", "{}: {} perlu persetujuanmu."),
];
