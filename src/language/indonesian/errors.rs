//! Errors of sessions, GitHub, and git. `{}` is what was filled in.

pub const TEXTS: &[(&str, &str)] = &[
    (
        "{} programs of {} cannot be stopped",
        "{} program milik {} tidak bisa dihentikan",
    ),
    (
        "{} programs of this worker cannot be stopped",
        "{} program milik worker ini tidak bisa dihentikan",
    ),
    (
        "This file is not UTF-8 text, so it is read only.",
        "File ini bukan teks UTF-8, jadi hanya bisa dibaca.",
    ),
    (
        "Check exactly one PR to merge.",
        "Centang tepat satu PR untuk di-merge.",
    ),
    (
        "Check at least one item first.",
        "Centang minimal satu dulu.",
    ),
    (
        "Leader {} is closed. Open it first.",
        "Leader {} tertutup. Buka dulu.",
    ),
    (
        "The leader has stopped. Reopen it first.",
        "Leader sudah berhenti. Buka lagi dulu.",
    ),
    (
        "The leader's input box has text. Send or clear it first.",
        "Kotak ketik leader masih berisi teks. Kirim atau kosongkan dulu.",
    ),
    (
        "The leader is not ready. Check its screen first.",
        "Leader belum siap. Lihat layarnya dulu.",
    ),
    ("git is still {}", "git masih {}"),
    ("still loading", "masih memuat"),
    (
        "no branch is open, so there is nothing to push",
        "tidak ada branch yang terbuka, jadi tidak ada yang di-push",
    ),
    (
        "no branch is open, so there is nothing to pull into",
        "tidak ada branch yang terbuka, jadi tidak bisa pull",
    ),
    (
        "check the files to discard first",
        "centang dulu file yang mau dibuang",
    ),
    (
        "check the files to commit first",
        "centang dulu file yang mau di-commit",
    ),
    ("no files are checked", "tidak ada file yang dicentang"),
    (
        "The worker is deleted, but this is left: {}",
        "Worker sudah dihapus, tapi ini masih tersisa: {}",
    ),
    (
        "{} is deleted, but this is left: {}",
        "{} sudah dihapus, tapi ini masih tersisa: {}",
    ),
    (
        "PR #{} from {} to {} is already open.",
        "PR #{} dari {} ke {} sudah terbuka.",
    ),
    (
        "The push failed, so there is no PR",
        "Push gagal, jadi PR tidak dibuat",
    ),
    (
        "The commits were pushed, but the PR was not created",
        "Commit sudah di-push, tapi PR tidak berhasil dibuat",
    ),
    ("{} is already running", "{} sudah berjalan"),
    ("the leader is not open", "leader tidak terbuka"),
    ("{} is not running", "{} tidak sedang berjalan"),
    (
        "{} has changed, look at it again",
        "{} sudah berubah, lihat lagi",
    ),
    (
        "{} is running, stop it first",
        "{} sedang berjalan, hentikan dulu",
    ),
    (
        "the command has changed since it was proposed",
        "perintahnya sudah berubah sejak diusulkan",
    ),
    (
        "no other account is checked for this project",
        "tidak ada akun lain yang dicentang untuk projek ini",
    ),
    ("this account cannot be used", "akun ini tidak bisa dipakai"),
    ("the worker does not exist", "worker itu tidak ada"),
    ("this worker is gone", "worker ini sudah tidak ada"),
    (
        "account '{}' does not exist: {} not found",
        "akun '{}' tidak ada: {} tidak ditemukan",
    ),
    (
        "account {} already has a longer copy of this conversation",
        "akun {} sudah punya salinan percakapan ini yang lebih panjang",
    ),
    (
        "cannot copy the conversation",
        "percakapan tidak bisa disalin",
    ),
    (
        "some files could not be deleted, try again: {}",
        "sebagian file tidak bisa dihapus, coba lagi: {}",
    ),
    (
        "this worker has new changes, check again before deleting",
        "worker ini punya perubahan baru, periksa lagi sebelum menghapus",
    ),
    (
        "there are no changes to commit",
        "tidak ada perubahan untuk di-commit",
    ),
    (
        "the branch has changed since this was proposed",
        "branch-nya sudah berubah sejak ini diusulkan",
    ),
    ("commit {} of {}", "commit {} dari {}"),
    (
        "On the branch: {}. The push failed",
        "Sudah di branch: {}. Push gagal",
    ),
    (
        "On the branch: {}. Pushed. Creating the PR failed",
        "Sudah di branch: {}. Sudah di-push. PR gagal dibuat",
    ),
    (
        "Pushed. Creating the PR failed",
        "Sudah di-push. PR gagal dibuat",
    ),
    ("The push failed", "Push gagal"),
    ("Creating the PR failed", "PR gagal dibuat"),
    (
        "this project has no remote, so push and PR are not possible",
        "projek ini tidak punya remote, jadi push dan PR tidak bisa",
    ),
    (
        "this project has no remote, so a PR is not possible",
        "projek ini tidak punya remote, jadi PR tidak bisa",
    ),
    (
        "This project has no remote, so a PR is not possible.",
        "Projek ini tidak punya remote, jadi PR tidak bisa.",
    ),
    (
        "all commits are already pushed",
        "semua commit sudah di-push",
    ),
    (
        "there are still uncommitted changes",
        "masih ada perubahan yang belum di-commit",
    ),
    ("cannot run git", "git tidak bisa dijalankan"),
    ("git has no output", "git tidak memberi keluaran"),
    ("git was stopped", "git dihentikan"),
    ("cannot run {}", "{} tidak bisa dijalankan"),
    ("cannot run gh", "gh tidak bisa dijalankan"),
    ("cannot run curl", "curl tidak bisa dijalankan"),
    ("cannot run ssh", "ssh tidak bisa dijalankan"),
    ("cannot run open", "open tidak bisa dijalankan"),
    (
        "several projects are named {}, use the full path",
        "ada beberapa projek bernama {}, pakai path lengkapnya",
    ),
    (
        "project {} is not selected for this leader",
        "projek {} tidak dipilih untuk leader ini",
    ),
    (
        "{} workers are already running, wait or stop one of them",
        "sudah ada {} worker berjalan, tunggu atau hentikan salah satu",
    ),
    (
        "account {} is not checked for this project",
        "akun {} tidak dicentang untuk projek ini",
    ),
    ("there is no worker account yet", "belum ada akun worker"),
    (
        "worker name {} is taken, pick another",
        "nama worker {} sudah dipakai, pilih yang lain",
    ),
    ("at most {} letters", "maksimal {} huruf"),
    (
        "another leader has this name",
        "sudah ada leader dengan nama ini",
    ),
    ("unknown leader", "leader tidak dikenal"),
    ("unknown worker", "worker tidak dikenal"),
    ("unknown project", "projek tidak dikenal"),
    ("Pick an account for {}.", "Pilih akun untuk {}."),
    ("leader {} does not exist", "leader {} tidak ada"),
    (
        "{} still has workers: {}. Delete them first in F7 WORKER.",
        "{} masih punya worker: {}. Hapus dulu di F7 WORKER.",
    ),
    (
        "cannot move the leader folder",
        "folder leader tidak bisa dipindah",
    ),
    ("the leader name is empty", "nama leader kosong"),
    (
        "cannot create the leader folder",
        "folder leader tidak bisa dibuat",
    ),
    ("{} is in use", "{} sedang dipakai"),
];
