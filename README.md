# Quayra

Dock, bar atas, dan launcher untuk Windows 10/11 dalam satu aplikasi. Quayra menggantikan
taskbar Windows, ditulis dengan Rust dan Slint, dan tidak pernah membuka koneksi jaringan.

## Memasang

Butuh [Rust](https://rustup.rs) dan Visual Studio Build Tools (komponen C++).

```powershell
.\scripts\install.ps1
```

Skrip ini membangun Quayra, memasangnya di `%LOCALAPPDATA%\Programs\Quayra`, dan membuat
shortcut di Start Menu. Untuk menghapusnya, jalankan dengan `-Uninstall`.

Tutup Muelle, Raycast, atau PowerToys Run lebih dulu, karena memakai taskbar atau
`Alt+Space` yang sama. Untuk menjalankan Quayra otomatis, nyalakan **Jalankan saat Windows
menyala** di Pengaturan.

## Bar atas

| Item | Klik untuk |
| --- | --- |
| Logo Quayra | Pengaturan, Task Manager, kunci, tidur, mulai ulang, matikan |
| Cari, Tampilan tugas | Membuka launcher atau semua jendela |
| Panah | Ikon tray semua aplikasi, dengan klik kiri, klik ganda, dan klik kanan |
| Jaringan, volume, baterai | Wi-Fi, Bluetooth, volume, kecerahan, media, mode gelap |
| Lonceng atau jam | Kalender dan notifikasi |

Ikon mikrofon atau kamera muncul selama ada aplikasi yang memakainya. Bahasa keyboard muncul
jika ada lebih dari satu. Posisi tiap item diatur di Pengaturan, halaman Bar atas.

Aplikasi yang sudah berjalan diminta mengirim ulang ikon tray-nya saat Quayra dibuka. Beberapa
aplikasi mengabaikan permintaan itu, dan baru muncul setelah dibuka ulang atau jika Quayra
berjalan lebih dulu.

## Start Windows

Di Pengaturan, halaman Umum, tombol Start di Dock bisa dihilangkan, dan tombol Windows di
keyboard bisa membuka Quayra sebagai gantinya. Kombinasi seperti Win+E tetap berfungsi.

## Dock

| Tindakan | Hasil |
| --- | --- |
| Klik ikon | Membuka aplikasi, menampilkan jendelanya, atau meminimalkan jendela yang aktif |
| Arahkan kursor | Pratinjau jendela; klik untuk pindah, × untuk menutup |
| Klik kanan | Pilih jendela, buka jendela baru, pin atau lepas pin, tutup |
| Geser pin | Mengubah urutan |

## Launcher

| Tombol | Fungsi |
| --- | --- |
| `Alt+Space` | Buka atau tutup launcher |
| `Ctrl+Alt+V` | Riwayat clipboard |
| `Enter` | Jalankan, buka, atau tempel |
| `Ctrl+Enter` | Salin tanpa menempel, atau tampilkan file di foldernya |
| `Ctrl+Delete` | Hapus teks dari riwayat |
| `Esc` | Kembali atau tutup |

Ketik nama aplikasi atau file, hitungan seperti `125 * 48`, atau perintah seperti `kunci`,
`setengah kiri`, dan `riwayat clipboard`. Aplikasi yang sering dipakai naik ke atas.

## Konfigurasi

Sebagian besar pengaturan ada di jendela Pengaturan. Sisanya ada di
`%APPDATA%\Quayra\config.toml`. Buka lewat perintah **Buka berkas konfigurasi**, lalu
jalankan **Muat ulang konfigurasi**. Jika ada `config.toml` di samping `quayra.exe`, berkas itu yang
dipakai.

```toml
[files]
folders = ['D:\Proyek']            # dicari selain Desktop, Documents, Downloads, dst.

[[quicklinks]]
name = "GitHub"
keyword = "gh"                      # ketik: gh slint
url = "https://github.com/search?q={query}"

[[snippets]]
name = "Alamat kantor"
keyword = "alamat"
text = """
Jl. Contoh No. 1
Jakarta"""
```

Komentar di `config.toml` hilang saat pengaturan disimpan dari jendela Pengaturan.

## Privasi

Riwayat clipboard hanya berisi teks, disimpan di komputer ini, dan dienkripsi untuk akun
Windows Anda. Teks yang ditandai rahasia oleh password manager tidak disimpan. Matikan di
Pengaturan, atau hapus lewat perintah **Hapus riwayat clipboard**.

## Jika taskbar Windows tidak kembali

Taskbar kembali saat Quayra ditutup, juga setelah crash. Jika tidak:

```powershell
& "$env:LOCALAPPDATA\Programs\Quayra\quayra.exe" --restore
```

## Pengembangan

```powershell
cargo test
cargo clippy --all-targets
```

Rancangan dan alasannya ada di
[docs/superpowers/specs](docs/superpowers/specs/2026-12-23-quayra-design.md).
