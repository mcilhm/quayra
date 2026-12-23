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
`%APPDATA%\Quayra\config.toml`. Buka lewat perintah **Edit config.toml**, lalu jalankan
**Reload Quayra Config**. Jika ada `config.toml` di samping `quayra.exe`, berkas itu yang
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
Pengaturan, atau hapus lewat perintah **Hapus Riwayat Clipboard**.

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
