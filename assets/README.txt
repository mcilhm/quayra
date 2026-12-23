Quayra — Command Horizon Icon Asset Pack
========================================

Isi Paket:
- svg/
  - quayra-icon-light.svg : Ikon utama (Warm Alabaster #FAF9F6 + Carbon Ink #141517 + Terracotta #C94A22)
  - quayra-icon-dark.svg  : Ikon varian gelap (Carbon Ink #141517 + Alabaster #F5F4F0 + Terracotta #DE5A30)
  - quayra-tray-light.svg : Ikon System Tray putih polos (untuk Taskbar Windows mode gelap)
  - quayra-tray-dark.svg  : Ikon System Tray hitam polos (untuk Taskbar Windows mode terang)
- ico/
  - icon.ico              : Multi-resolusi (16, 24, 32, 48, 64, 128, 256 px) siap pakai untuk winresource di Rust
  - icon-dark.ico         : Multi-resolusi varian gelap
  - tray-light.ico        : Multi-resolusi System Tray putih (16–64 px)
  - tray-dark.ico         : Multi-resolusi System Tray hitam (16–64 px)
- png/
  - Export PNG transparan siap pakai (16 px hingga 512 px)

Cara Pasang di Rust (build.rs):
Salin `ico/icon.ico` ke `assets/icon.ico`, lalu gunakan `winresource`:
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.compile().expect("Gagal menyematkan ikon Windows");
