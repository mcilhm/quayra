# Dokumen Rancangan Arsitektur: Quayra

- **Tanggal:** 2026-12-23
- **Target Platform:** Windows 10 / Windows 11 (x86_64)
- **Bahasa & UI:** Rust + Slint `~1.19` (`renderer-software`, dirender oleh CPU)
- **Sifat Aplikasi:** 100% Offline, Single Binary (`quayra.exe`), Konsumsi RAM & CPU Minimal

> **Pembaruan 2026-12-24.** Quayra kini ditujukan untuk menggantikan Muelle dan Raycast sepenuhnya. Bagian 8 mencatat keputusan yang mengubah rancangan awal. Jika bagian lain berbeda dengan bagian 8, bagian 8 yang berlaku.

---

## 1. Tujuan & Alasan Produk (Intent & Why)

Pengguna desktop Windows yang menginginkan **Floating Dock** minimalis (ala Muelle) sekaligus **Command Launcher** cepat berbasis keyboard (ala Raycast) biasanya terpaksa menjalankan dua aplikasi terpisah yang sering kali dibangun di atas Electron/WebView atau runtime berat, sehingga memakan ratusan MB RAM di latar belakang.

**Quayra** menggabungkan kedua utilitas tersebut ke dalam **satu proses binary Rust native tunggal** di atas Slint `~1.19` dan Direct3D. Tujuannya adalah menghadirkan pengalaman visual transparan/glassmorphism yang halus dan kemunculan Launcher `0 ms` lewat shortcut global `Alt + Space`, tanpa request jaringan sama sekali, tanpa *polling loop* di latar belakang (0% CPU saat idle), serta jejak memori serendah mungkin.

---

## 2. Goals, Non-Goals, & Anti-Goals

### Goals
1. **Satu Binary Tunggal:** Floating Dock dan Command Launcher berjalan dalam satu proses `quayra.exe` tanpa console window pada mode rilis (`windows_subsystem = "windows"`).
2. **Floating Dock:** Mengambang di bagian bawah monitor utama, transparan bergaya glassmorphism, tanpa border/titlebar OS, tidak muncul di Taskbar Windows maupun switcher `Alt + Tab`, memiliki animasi hover halus + label tooltip, tidak mencuri fokus dari aplikasi aktif saat diklik, dan meluncurkan aplikasi yang di-pin di `config.toml`.
3. **Command Launcher (`Alt + Space`):** Muncul instan di tengah atas layar dengan fokus keyboard langsung terkunci pada kolom pencarian. Mendukung navigasi penuh via keyboard (`Up`, `Down`, `Enter`, `Esc`), pencarian fuzzy aplikasi terinstal dari Start Menu Windows (`.lnk`), kalkulator ekspresi matematika instan (tekan `Enter` untuk salin hasil ke Clipboard), dan perintah sistem Windows (`Lock`, `Sleep`, `Restart`, serta utilitas internal `Reload Config` dan `Quit Quayra`).
4. **Hemat RAM & 0% Idle CPU:** Menggunakan arsitektur murni *event-driven* berbasis Win32 message loop (`WM_HOTKEY` dan `WindowEvent::Focused(false)`), ekstraksi ikon terukur dengan bounded LRU cache, serta reuse buffer pencarian.
5. **Offline secara Bawaan & Konfigurasi Lokal** (diubah di bagian 8.13): Seluruh konfigurasi disimpan dalam berkas `config.toml` lokal tanpa koneksi jaringan, analitik, atau dependensi WebView/Chromium.
6. **Arsitektur Modular Ketat:** Pemisahan satu arah antara **Komponen UI (`ui/` & `src/ui_bridge/`)**, **Fitur/Domain (`src/features/`)**, dan **Layer OS (`src/os/`)**.

### Non-Goals (Di Luar Cakupan v1)
- Sistem plugin/ekstensi pihak ketiga atau runtime scripting (Lua/JS/WASM).
- Pengindeksan seluruh berkas hard-disk (seperti pembacaan tabel NTFS MFT ala Everything); pencarian difokuskan pada aplikasi terinstal (`.lnk`), aplikasi pin, kalkulator, dan perintah sistem.
- Pencarian web, AI chat, atau layanan daring lain. Pengecualiannya cuaca dan agenda, lihat bagian 8.13.
- Editor visual untuk semua opsi `config.toml`. Pengaturan Quayra menyediakan pengaturan bar atas dan indikator Dock. Perintah `Reload Quayra Config` memuat pengaturan lain dari berkas lokal.
- Multi-dock serentak di banyak monitor sekaligus (v1 menargetkan monitor utama dengan dukungan DPI scaling penuh).

### Anti-Goals (Kondisi Gagal Walau Secara Teknis Berjalan)
- Adanya thread *polling loop* (`sleep(10ms)`) untuk mengecek hotkey atau status fokus jendela.
- Munculnya ikon Quayra di Taskbar Windows atau `Alt + Tab`.
- Munculnya bingkai persegi/bayangan kotak DWM di sekitar area transparan Dock ketika ikon membesar saat di-hover.
- Pemakaian RAM membengkak puluhan MB hanya karena memuat ratusan ikon `.lnk` resolusi penuh sekaligus saat startup.
- Tercampurnya pemanggilan `unsafe` Win32 API di dalam logika domain (`src/features/`) atau callback komponen Slint.

---

## 3. Batasan Teknis Ketat (Constraints)

1. **Konfigurasi Crate `slint` (`Cargo.toml`):**
   ```toml
   [dependencies]
   slint = { version = "~1.19", default-features = false, features = [
       "std",
       "compat-1-2",
       "backend-winit",
       "unstable-winit-030",
       "renderer-femtovg-wgpu",
   ] }
   ```
2. **Pemilihan Backend Direct3D Wajib Saat Startup:**
   ```rust
   slint::BackendSelector::new()
       .backend_name("winit".into())
       .require_d3d()
       .select()?;
   ```
   Direct3D wajib dipaksa agar surface WGPU transparan (`background: transparent`) bekerja stabil di Windows tanpa masalah alpha opaque pada driver Vulkan.
3. **Profil Kompilasi Rilis (`Cargo.toml`):**
   ```toml
   [profile.release]
   opt-level = "z"
   lto = true
   codegen-units = 1
   strip = true
   panic = "abort"
   ```
4. **Dependensi Eksternal yang Diizinkan:**
   - **Runtime (`[dependencies]`):**
     - `slint` (`~1.19`) untuk UI deklaratif terkompilasi.
     - `windows` (`0.58` atau seri `0.61` stabil terbaru yang kompatibel) dengan feature flags Win32 minimal yang benar-benar dipakai (`Win32_Foundation`, `Win32_UI_WindowsAndMessaging`, `Win32_UI_Shell`, `Win32_Graphics_Dwm`, `Win32_Graphics_Gdi`, `Win32_System_Com`, `Win32_System_Power`, `Win32_System_Shutdown`, `Win32_System_DataExchange`, `Win32_System_Memory`, `Win32_System_Threading`, `Win32_Security`, `Win32_UI_HiDpi`).
     - `global-hotkey` (`0.11`) untuk pendaftaran `Alt + Space` (atau hotkey kustom dari `config.toml`).
     - `nucleo-matcher` (`0.3`) untuk pencocokan fuzzy berkecepatan tinggi tanpa alokasi berlebih.
     - `serde` (`1.0`, `derive`) + `toml` (`0.8`) untuk serialisasi `config.toml`.
   - **Build-Time Saja (`[build-dependencies]`, 0 byte di RAM runtime):**
     - `slint-build` (`~1.19`) untuk kompilasi `.slint`.
     - `winresource` (`0.1`) untuk menyematkan `assets/ico/icon.ico` (multi-resolusi `16-256 px` dari *Quayra Command Horizon Icon Asset Pack*) langsung ke PE header `quayra.exe` melalui Windows SDK `rc.exe`.
     - `image` (`0.25`, `default-features = false`, `features = ["png"]`) untuk mendekode `assets/png/quayra-light-64.png` (`3.15 KB`) dan `assets/png/quayra-dark-64.png` (`2.88 KB`) pada waktu kompilasi menjadi buffer piksel mentah `64x64` RGBA8 (`16 KB` per varian) di `$OUT_DIR`.
   - Tidak boleh ada `reqwest`, `ureq`, `tokio`, `webview2`, atau crate jaringan/async runtime berat.

---

## 4. Pendekatan Arsitektur yang Dipertimbangkan (Approaches)

Tiga pendekatan siklus hidup Window & GPU Swapchain telah dievaluasi:

### Pendekatan 1: Dual Persistent Window dengan Event-Driven Show/Hide & Framebuffer Ringkas (DIPILIH)
`DockWindow` dan `LauncherWindow` dibuat satu kali saat startup di atas `slint::run_event_loop_until_quit()`, dengan ukuran window dibatasi ketat sesuai dimensi komponennya (`DockWindow` menyesuaikan jumlah pin misal `~480x88` fisik/logis, `LauncherWindow` `640x420`). Saat Launcher ditutup (`Esc` atau kehilangan fokus), window disembunyikan via `.window().hide()` dan model hasil dikosongkan ke daftar ringkas tanpa menghancurkan swapchain Direct3D.
- **Alasan Dipilih:** Waktu buka Launcher `0 ms` (instan mutlak), nol kedipan frame pertama DWM (*zero first-frame flash*), bebas risiko kebocoran/fragmentasi heap driver Direct3D akibat bongkar-pasang swapchain ratusan kali sehari, serta pemisahan gaya Win32 `HWND` antara Dock (`WS_EX_NOACTIVATE`) dan Launcher (fokus keyboard aktif) sangat bersih. Tambahan working-set buffer `640x420` hanya berkisar ~4-6 MB.

### Pendekatan 2: Persistent Dock + On-Demand Launcher (Drop & Recreate Swapchain)
`LauncherWindow` baru di-instansiasi setiap kali `Alt + Space` ditekan dan di-`drop` penuh saat ditutup.
- **Alasan Ditolak:** Menimbulkan jeda pembuatan `HWND` + swapchain Direct3D ~30-80 ms setiap pemanggilan, berisiko memunculkan *flash* 1 frame sebelum DWM menerapkan komposisi alpha, dan memicu kenaikan memori bertahap pada sejumlah driver GPU Windows saat swapchain dibuat-dihancurkan berulang kali.

### Pendekatan 3: Single Fullscreen Transparent Overlay Canvas
Menggabungkan Dock dan Launcher ke dalam satu `Window` Slint seukuran penuh layar monitor dengan klik-tembus (*click-through*) dinamis.
- **Alasan Ditolak:** Justru paling boros VRAM/RAM karena framebuffer Direct3D harus sebesar resolusi penuh monitor (1080p/4K), serta rawan bug fokus keyboard dan hit-testing di Windows 11.

---

## 5. Rancangan Arsitektur Modular (UI, Features, OS)

### 5.1 Aturan Arah Dependensi
1. **`ui/` (Slint) & `src/ui_bridge/`** hanya mengenal tipe primitif Slint (`SharedString`, `Image`, `ModelRc`) dan memancarkan callback ke `app_controller`. Tidak boleh mengimpor `windows::*` atau membaca file.
2. **`src/features/` (Domain)** adalah Rust murni (100% aman, bebas `unsafe`, tidak mengimpor `slint` maupun `windows`). Seluruh interaksi keluar dilakukan lewat trait abstraksi (`src/os/traits.rs`), sehingga semua fitur domain dapat diuji penuh dengan `cargo test`.
3. **`src/os/` (Layer OS)** mengisolasi seluruh kode spesifik Win32 API (`unsafe`), COM, DWM, ekstraksi `HWND` dari `winit`, dan `global-hotkey`.
4. **`src/app_controller.rs`** menjadi satu-satunya penghubung yang merangkai event dari `os/`, logika dari `features/`, dan pembaruan view-model ke `ui_bridge/`.

### 5.2 Struktur Direktori Proyek
```text
Quayra/
├── Cargo.toml
├── build.rs                       # Kompilasi Slint + sematkan assets/ico/icon.ico & decode PNG 64px ke RGBA8
├── assets/                        # Quayra Command Horizon Icon Asset Pack
│   ├── ico/                       # icon.ico, icon-dark.ico, tray-light.ico, tray-dark.ico
│   ├── png/                       # quayra-light-{32..512}.png, quayra-dark-{32..512}.png, tray-*.png
│   └── svg/                       # quayra-icon-light.svg, quayra-icon-dark.svg, quayra-tray-*.svg
├── ui/
│   ├── theme/
│   │   └── tokens.slint           # Design tokens: warna kaca, kontras teks, radius, durasi animasi
│   ├── components/
│   │   ├── glass_surface.slint    # Kontainer glassmorphism reusable (fill translusen + 1px specular border)
│   │   ├── dock_icon.slint        # Item aplikasi di Dock (animasi hover lift/scale + pill tooltip)
│   │   ├── search_input.slint     # Input pencarian Launcher (penanganan tombol Up/Down/Enter/Esc)
│   │   └── result_item.slint      # Baris hasil Launcher (ikon/badge kategori, judul, subjudul, state aktif)
│   ├── windows/
│   │   ├── dock_window.slint      # Komposisi jendela Floating Dock
│   │   └── launcher_window.slint  # Komposisi jendela Command Launcher
│   └── app.slint                  # Entry point kompilasi Slint (re-export DockWindow, LauncherWindow, struct UI)
└── src/
    ├── main.rs                    # Inisialisasi D3D BackendSelector, wiring AppController, run_event_loop_until_quit
    ├── brand_icon.rs              # Pemuat buffer 64x64 RGBA8 hasil build.rs untuk ikon window & UI Quayra
    ├── app_controller.rs          # Koordinator event antara OS <-> Features <-> UI Bridge
    ├── ui_bridge/
    │   ├── mod.rs
    │   ├── dock_vm.rs             # Sinkronisasi model item pin & konversi RGBA8 ke slint::Image
    │   └── launcher_vm.rs         # Sinkronisasi VecModel hasil pencarian, fokus input, show/hide window
    ├── features/
    │   ├── mod.rs
    │   ├── config/
    │   │   ├── mod.rs
    │   │   └── schema.rs          # Struct AppConfig, DockConfig, PinConfig, LauncherConfig + parser/default TOML
    │   ├── dock/
    │   │   └── mod.rs             # Resolusi daftar pin, ekspansi env var (%WINDIR%, %APPDATA%), aksi klik
    │   ├── calculator/
    │   │   └── mod.rs             # Recursive-descent math evaluator (+, -, *, /, %, ^, (), sqrt, abs, pi)
    │   ├── system_commands/
    │   │   └── mod.rs             # Definisi Lock, Sleep, Restart, Reload Config, Quit + guard konfirmasi
    │   ├── search/
    │   │   └── mod.rs             # Engine fuzzy nucleo-matcher dengan reusable UTF-32 scratch buffer
    │   └── launcher/
    │       └── mod.rs             # State machine Launcher (query, selected_index, two-step confirm, eksekusi)
    └── os/
        ├── mod.rs
        ├── traits.rs              # Trait PlatformServices (launch, power, clipboard, icon loader) + struct RgbaIcon
        └── windows/
            ├── mod.rs
            ├── single_instance.rs # Named Mutex guard + sinyal IPC WM_APP untuk cegah duplikasi proses
            ├── shell_events.rs   # Helper HWND tersembunyi penerima ABN_FULLSCREENAPP & sinyal IPC (0 polling)
            ├── hwnd.rs           # Ekstraksi Win32 HWND dari Slint Window via WinitWindowAccessor
            ├── window_style.rs   # Flag WS_EX_TOOLWINDOW/NOACTIVATE/TOPMOST, DWM corner/border, aktivasi fokus
            ├── monitor.rs        # Pembacaan work-area & DPI monitor utama, penempatan posisi Dock & Launcher
            ├── hotkey.rs         # Pendaftaran GlobalHotKeyManager di main thread + callback event-driven
            ├── shortcuts.rs      # Pemindaian Start Menu .lnk & resolusi COM IShellLinkW
            ├── icons.rs          # Ekstraksi HICON -> RGBA8 48x48 (Dock) & 32x32 bounded LRU cache (Launcher)
            ├── process.rs        # Peluncuran non-blocking via ShellExecuteExW
            ├── power.rs          # LockWorkStation, SetSuspendState, AdjustTokenPrivileges + ExitWindowsEx
            └── clipboard.rs      # Penyalinan teks UTF-16 ke Win32 Clipboard (CF_UNICODETEXT)
```

---

## 6. Spesifikasi Teknis Tiap Sub-Sistem

### 6.1 Manajemen Jendela Win32, Transparansi Glassmorphism, & Fokus (`src/os/windows/`)
- **Tata letak desktop:** Dock Quayra mengambang di bawah dan bar tipis Quayra mengambang di tepi atas. Pengaturan Quayra menempatkan nama aplikasi aktif, pencarian, pengaturan, dan jam di kiri, tengah atau kanan. Jendela terbuka dikelompokkan di ikon aplikasi pada Dock. Klik kanan ikon untuk memilih jendela. Kedua panel membaca area kerja Windows dan bergeser jika bertumpang tindih dengan panel mengambang yang terdeteksi.
- **Ekstraksi `HWND`:** Menggunakan `slint::winit_030::WinitWindowAccessor::with_winit_window` lalu membaca `RawWindowHandle::Win32` untuk mendapatkan `HWND` sesaat setelah `.show()` pertama atau pembuatan window.
- **Strategi Transparansi Bebas Artefak Kotak DWM (Engineering Call):**
  - Jendela Slint menggunakan `no-frame: true;` dan `background: transparent;`.
  - Pada Windows 11, DWM secara bawaan menambahkan *rounded border & rectangular drop shadow* di sekeliling batas luar `HWND`. Untuk `DockWindow` (tinggi logis `92px`: bar kaca `56px` di bawah + `36px` ruang transparan di atas untuk ikon membesar & tooltip saat hover), border DWM pada batas `HWND` akan merusak tampilan karena menggambar kotak di area kosong atas. Oleh karena itu, `DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND)` diterapkan pada outer `HWND` transparan, dan permukaan kaca bundar (*Dark Graphite Glass*: fill translusen berlapis `rgba(18, 20, 26, 0.86)` + highlight tepi atas/border spekular `1px` `rgba(255, 255, 255, 0.14)` + bayangan lembut) dirender langsung oleh GPU via FemtoVG di dalam kanvas Slint. Teknik yang sama dipakai pada `LauncherWindow` sehingga tampilannya konsisten 100% di Windows 10 maupun Windows 11 tanpa kebocoran bayangan kotak DWM.
- **Flag `DockWindow`:**
  - `GWL_EXSTYLE`: Tambahkan `WS_EX_TOOLWINDOW`, hapus `WS_EX_APPWINDOW` (wajib dihapus karena `winit` sering menyetel flag ini sehingga jendela tetap bocor ke Taskbar), dan tambahkan `WS_EX_NOACTIVATE` (klik pada Dock meluncurkan aplikasi tanpa merebut fokus aktif secara kasar, sementara event hover & klik mouse tetap diterima penuh).
  - Z-Order & Posisi Pasif (`respect_taskbar_work_area`): `SetWindowPos` dengan `HWND_TOPMOST` + `SWP_NOACTIVATE`. Jika `dock.respect_taskbar_work_area = true` (default), Dock membaca `MONITORINFO.rcWork` secara **pasif** (tidak pernah mengubah/menyusutkan work-area global Windows lewat `ABM_SETPOS` atau `SPI_SETWORKAREA`) sehingga mengambang tepat di atas Taskbar Windows dengan jarak `dock.margin_bottom_px` (default `10px`). Jika `false`, Dock memakai batas bawah fisik `MONITORINFO.rcMonitor` (cocok bagi pengguna yang menyembunyikan Taskbar Windows secara otomatis).
  - Tombol Akses Launcher pada Dock: Di ujung kanan Dock (dipisahkan garis kaca vertikal `1px`) selalu terdapat satu tombol aksi **Launcher/Search** bawaan. Mengklik tombol ini membuka/menutup `LauncherWindow`.
  - Auto-Hide Saat Aplikasi Fullscreen (`hide_on_fullscreen`): Jika `dock.hide_on_fullscreen = true` (default), Quayra mendaftarkan satu helper `HWND` kecil tak terlihat (`shell_events.rs`, kelas `QuayraShellEventReceiver`) ke `SHAppBarMessage(ABM_NEW)` (hanya menerima notifikasi, tanpa mereservasi ruang layar, dan melepasnya lewat `ABM_REMOVE` saat keluar) pada main thread yang sama dengan message loop `winit`. Saat pesan `ABN_FULLSCREENAPP` masuk (`lParam != 0`, misal menonton video layar penuh atau bermain game), `DockWindow` disembunyikan sementara dan ditampilkan kembali otomatis saat keluar dari mode fullscreen (`lParam == 0`), tanpa menyentuh `WndProc` internal `winit` dan **0% polling**.
- **Flag & Siklus Fokus `LauncherWindow`:**
  - `GWL_EXSTYLE`: Tambahkan `WS_EX_TOOLWINDOW`, hapus `WS_EX_APPWINDOW` (tidak muncul di Taskbar maupun `Alt + Tab`), **tanpa** `WS_EX_NOACTIVATE`.
  - Posisi: Tengah horizontal monitor utama, pada `~22%` tinggi vertikal dari atas layar (ergonomis ala Raycast).
  - Saat `Alt + Space` ditekan: Jika sedang tersembunyi, panggil `.window().show()`, posisikan dengan `SetWindowPos(..., HWND_TOPMOST, ...)`, panggil `SetForegroundWindow(hwnd)` (diizinkan oleh Win32 karena thread baru saja menerima pesan `WM_HOTKEY`), dan panggil fungsi Slint `focus-search-input()`. Jika Launcher sudah terbuka dan fokus, menekan `Alt + Space` kembali akan menyembunyikannya (*toggle*).
  - Saat kehilangan fokus atau `Esc`: Pasang listener `window.on_winit_window_event` yang menangkap `winit::event::WindowEvent::Focused(false)`. Begitu fokus berpindah ke luar Launcher, segera panggil prosedur tutup bersih (`hide()`, kosongkan query, reset state konfirmasi) tanpa *polling*.

### 6.2 Global Hotkey Tanpa Polling, Fallback Konflik, & Single-Instance (`hotkey.rs` & `single_instance.rs`)
- **Single-Instance Guard:** Saat startup di `main.rs`, Quayra membuat Win32 Named Mutex `"Local\\QuayraSingleInstance_v1"` lewat `CreateMutexW`. Jika `GetLastError() == ERROR_ALREADY_EXISTS`, proses kedua tidak membuat Dock duplikat, melainkan mengirim pesan `PostMessageW(hwnd_receiver, WM_APP + 2, 0, 0)` ke `QuayraShellEventReceiver` milik proses pertama (agar proses pertama langsung memunculkan `LauncherWindow`), lalu proses kedua berhenti (`exit(0)`).
- **Global Hotkey Event-Driven:** `GlobalHotKeyManager::new()` dibuat langsung pada `main()` thread (thread yang sama yang menjalankan message loop Win32 milik `winit`).
- Mendaftarkan shortcut dari `config.toml` (default `"Alt+Space"`, hanya bereaksi pada `HotKeyState::Pressed` agar tidak terpicu dua kali saat tombol dilepas).
- Memasang `GlobalHotKeyEvent::set_event_handler(Some(move |event| { ... }))` yang memanggil `slint::invoke_from_event_loop(...)`. Hasilnya: **0 thread background tambahan dan 0% pemakaian CPU saat aplikasi diam**.
- **Fallback Anti-Terkunci Saat Hotkey Konflik:** Karena binary rilis berjalan tanpa jendela konsol (`windows_subsystem = "windows"`) dan tanpa ikon Taskbar/Tray, jika pendaftaran hotkey gagal (misal `Alt+Space` sudah dikuasai PowerToys Run), Quayra tetap menjalankan Floating Dock **dan** langsung menampilkan `LauncherWindow` satu kali saat startup dengan banner peringatan non-fatal di dalam UI (`"Shortcut Alt+Space sedang dipakai aplikasi lain. Ubah di config.toml lalu jalankan Reload Config, atau klik tombol Search di Dock."`). Dengan adanya tombol Search di Dock serta aktivasi ulang lewat `quayra.exe`, pengguna tidak pernah terjebak harus membuka Task Manager untuk memuat ulang konfigurasi atau keluar dari Quayra.

### 6.3 Pengindeksan Aplikasi `.lnk` & Strategi Hemat Memori Ikon (`shortcuts.rs` & `icons.rs`)
- **Sumber Pemindaian Start Menu:**
  1. `%APPDATA%\Microsoft\Windows\Start Menu\Programs`
  2. `%PROGRAMDATA%\Microsoft\Windows\Start Menu\Programs`
- **Resolusi `.lnk`:** Memindai berkas `.lnk` hingga kedalaman direktori 5 tingkat, membaca metadata lewat COM `IShellLinkW` + `IPersistFile` (`CoInitializeEx` dengan `COINIT_APARTMENTTHREADED`). Entri dideduplikasi berdasarkan nama tampilan (*case-insensitive*) dan menyimpan struct ringan `IndexedApp { name, subtitle, launch_path, working_dir, args }` (ukuran total ratusan aplikasi di RAM < `200 KB`).
- **Anggaran Memori Ikon (Eager untuk Dock, Lazy LRU untuk Launcher):**
  - **Dock (`48x48` RGBA8):** Hanya diekstrak satu kali untuk aplikasi yang di-pin di `config.toml` (misal 5-12 item = `< 115 KB` RAM).
  - **Launcher (`32x32` RGBA8):** Tidak pernah memuat seluruh ikon Start Menu saat startup. Ikon hanya diekstrak *on-demand* untuk maksimal `8` baris hasil pencarian yang tampil di layar, disimpan dalam **Bounded LRU Cache berkapasitas 32 ikon** (`32 * 32 * 32 * 4 byte = ~131 KB` RAM).
  - **Fallback Ikon:** Jika ekstraksi Win32 `SHGetFileInfoW` / `GetDIBits` gagal atau target tidak punya ikon, UI menampilkan badge huruf inisial aplikasi yang bersih sehingga tidak pernah error atau kosong.

### 6.4 Mesin Pencarian, Kalkulator, & Perintah Sistem (`src/features/`)
- **Urutan Prioritas Hasil (Maksimal 8 Baris):**
  1. **Kalkulator Cepat (`calculator`):** Mengevaluasi query jika mengandung operator/ekspresi matematika valid (`+`, `-`, `*`, `/`, `%`, `^`, tanda kurung `(...)`, angka desimal, fungsi `sqrt(...)`, `abs(...)`, konstanta `pi`). Angka tunggal tanpa operasi (misal `"7"`) tidak dianggap ekspresi kalkulator agar tidak mengganggu pencarian aplikasi bernama angka (misal `7-Zip`). Menekan `Enter` pada hasil kalkulator menyalin angka hasil ke Clipboard Windows dan menutup Launcher.
  2. **Perintah Sistem & Kontrol Quayra (`system_commands`):** Dicocokkan bersama aplikasi menggunakan `nucleo-matcher`:
     - `Lock Screen` (kata kunci: `lock`, `kunci`) -> memanggil `LockWorkStation()`.
     - `Sleep` (kata kunci: `sleep`, `tidur`, `suspend`) -> memanggil `SetSuspendState(false, false, false)`.
     - `Restart Windows` (kata kunci: `restart`, `reboot`) -> mengaktifkan privilege `SE_SHUTDOWN_NAME` pada token proses lalu memanggil `ExitWindowsEx(EWX_REBOOT, ...)`.
     - `Toggle Theme (Terang / Gelap)` (kata kunci: `theme`, `tema`, `dark`, `light`, `terang`, `gelap`) -> mengganti mode warna antara **Mode Terang (Utama)** dan **Mode Gelap** secara langsung di UI serta menyimpan preferensi `theme` ke `config.toml`.
     - `Reload Quayra Config` (kata kunci: `reload`, `config`, `refresh`) -> membaca ulang `config.toml` dan memperbarui indeks aplikasi `.lnk` serta daftar pin Dock secara langsung tanpa restart aplikasi.
     - `Quit Quayra` (kata kunci: `quit`, `exit`, `keluar`) -> memanggil `slint::quit_event_loop()` untuk menutup proses secara bersih.
     - **Pengaman Konfirmasi 2-Langkah (Engineering Call):** Aksi berdampak besar (`Sleep`, `Restart Windows`, `Quit Quayra`) menggunakan pengaman *double-Enter*: tekanan `Enter` pertama mengubah subjudul baris menjadi `"Tekan Enter sekali lagi untuk konfirmasi (Esc untuk batal)"`, dan tekanan `Enter` kedua baru mengeksekusi perintah. `Lock Screen` dan aplikasi biasa langsung jalan dalam 1 kali `Enter`.
  3. **Pencarian Fuzzy Aplikasi (`search`):** Menggunakan `nucleo_matcher::Matcher` (`CaseMatching::Smart`, `Normalization::Smart`) dengan satu `Vec<char>` scratch buffer yang dipakai ulang antar ketikan (nol alokasi heap per karakter). Saat kolom pencarian kosong, Launcher menampilkan daftar ringkas aplikasi pin + perintah sistem populer agar tidak tampak kosong.

### 6.5 Skema Konfigurasi Lokal (`config.toml`)
- **Resolusi Lokasi File:** Pertama mengecek `./config.toml` di direktori yang sama dengan `quayra.exe` (mendukung mode *portable*). Jika tidak ada, menggunakan `%APPDATA%\Quayra\config.toml`. Jika belum pernah ada sama sekali, Quayra otomatis menuliskan file `config.toml` bawaan yang siap pakai pada jalankan pertama:
```toml
[general]
hotkey = "Alt+Space"
theme = "light" # "light" (Mode Terang Utama) | "dark" (Mode Gelap)
```
```toml
[dock]
icon_size_px = 44
margin_bottom_px = 10
respect_taskbar_work_area = true
hide_on_fullscreen = true
show_running_indicators = true

[taskbar]
enabled = true
margin_top_px = 0
left = ["foreground"]
center = []
right = ["launcher", "settings", "clock"]

[launcher]
max_results = 8

[[dock.pins]]
name = "File Explorer"
target = "%WINDIR%\\explorer.exe"

[[dock.pins]]
name = "Windows Terminal"
target = "wt.exe"
fallback_target = "%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"

[[dock.pins]]
name = "Notepad"
target = "%WINDIR%\\notepad.exe"

[[dock.pins]]
name = "Calculator"
target = "calc.exe"
```
*(Catatan: Jika `target` berupa nama perintah seperti `wt.exe` dan tidak ditemukan di `PATH`, Quayra otomatis mencoba `fallback_target` jika tersedia).*

### 6.6 Paket Aset Ikon (`assets/`) & Sistem Palet Warna Dual-Mode (`ui/theme/tokens.slint`)
- **Integrasi *Quayra Command Horizon Icon Asset Pack* (`assets/`):**
  - **PE Executable Icon:** `build.rs` langsung menyematkan `assets/ico/icon.ico` (multi-resolusi `16, 24, 32, 48, 64, 128, 256 px`, `27.7 KB`) ke PE resource `quayra.exe` lewat `winresource::WindowsResource::new().set_icon("assets/ico/icon.ico")`.
  - **Ikon Window & UI Dinamis Sesuai Tema:** `build.rs` mendekode `assets/png/quayra-light-64.png` dan `assets/png/quayra-dark-64.png` pada waktu kompilasi menjadi buffer piksel mentah `64x64` RGBA8 (`16 KB` per varian) di `$OUT_DIR`. Saat runtime, `src/brand_icon.rs` memuatnya tanpa dekoder PNG runtime untuk `winit::window::Icon`, ikon tombol Launcher pada Floating Dock, dan ikon perintah internal Quayra (otomatis bertukar antara varian terang & gelap mengikuti tema aktif).
- **Sistem Palet Warna Resmi (Mode Terang sebagai Utama + Mode Gelap):**
  Dikelola melalui `export global ThemeTokens` di `ui/theme/tokens.slint` sehingga seluruh komponen di `DockWindow` dan `LauncherWindow` berganti tema secara instan:

  | Token | Mode Terang (Utama / Default) | Mode Gelap |
  |---|---|---|
  | **Surface / Background** | `#FAF9F6` (*Warm Alabaster*, kaca `rgba(250, 249, 246, 0.92)`) | `#141517` (*Carbon Ink*, kaca `rgba(20, 21, 23, 0.90)`) |
  | **Border** | `#D8D6CE` | `#2B2D33` |
  | **Primary / Foreground** | `#141517` (kontras `17.4:1` AAA) | `#F5F4F0` (kontras `16.5:1` AAA) |
  | **Secondary / Muted Text** | `#5C5A54` (kontras `6.6:1` AA/AAA) | `#A3A098` (kontras `7.0:1` AAA) |
  | **Accent** | `#C94A22` (*Muted Terracotta*, kontras `4.72:1` AA) | `#DE5A30` (kontras `5.48:1` AA) |
  | **Selected Row Fill** | `rgba(201, 74, 34, 0.12)` | `rgba(222, 90, 48, 0.16)` |

  - Radius sudut berjenjang: kontainer utama `16px`, baris hasil & tombol ikon `10px`, badge kategori (`APP` / `CALC` / `SYS`) `6px`.
- **Interaksi Keyboard & State UI:**
  - `Up` / `Down`: Berpindah baris secara *wrap-around* (dari baris paling bawah kembali ke paling atas dan sebaliknya).
  - `Enter`: Menjalankan item terpilih (atau mengaktifkan konfirmasi langkah ke-2 untuk `Sleep`/`Restart`/`Quit`).
  - `Esc`: Jika sedang pada tahap konfirmasi langkah ke-2, membatalkan konfirmasi; jika tidak, langsung menyembunyikan `LauncherWindow`.
  - **UI States Lengkap:** State awal saat input kosong (daftar pintasan cepat), state tidak ada hasil (*empty state*: `"Tidak ditemukan aplikasi atau perintah untuk '...'"`), dan state error non-fatal (pesan subjudul/banner merah lembut di dalam Launcher jika target gagal dijalankan, tanpa membuat aplikasi crash).

---

## 7. Keputusan Default Engineer & Batas Implementer

### Keputusan Default (Engineering Calls)
1. **Rendering Glassmorphism di Kanvas FemtoVG + `DWMWCP_DONOTROUND` pada Outer HWND:** Mencegah bingkai kotak DWM bocor di area headroom animasi hover Dock dan menjamin konsistensi visual di Windows 10 & 11.
2. **Pembacaan `rcWork` Pasif (`respect_taskbar_work_area = true`):** Dock mengambang rapi di atas Taskbar Windows tanpa menyusutkan/mengubah *global desktop work-area* milik aplikasi lain.
3. **Auto-Hide Dock Saat Fullscreen (`hide_on_fullscreen = true`):** Memakai notifikasi event Win32 `ABN_FULLSCREENAPP` pada helper `HWND` tak terlihat (0% polling) agar Dock `HWND_TOPMOST` tidak menutupi video layar penuh atau game.
4. **Tombol Search di Ujung Dock + Single-Instance Guard + Banner Konflik Hotkey:** Menjamin pengguna selalu bisa membuka Launcher (untuk `Reload Quayra Config` atau `Quit Quayra`) walau `Alt + Space` bentrok dengan aplikasi lain, serta mencegah duplikasi Dock jika `quayra.exe` dibuka dua kali.
5. **Konfirmasi 2x `Enter` untuk `Sleep`, `Restart`, dan `Quit`:** Mencegah salah tekan yang langsung mematikan sesi kerja pengguna.
6. **Bounded LRU Icon Cache (32 ikon @ `32x32`):** Menjaga pemakaian RAM ikon Launcher di bawah `~135 KB` berapa pun banyaknya aplikasi terinstal di Windows.
7. **Pemanfaatan Langsung *Command Horizon Asset Pack* (`assets/ico/icon.ico` & `assets/png/quayra-{light,dark}-64.png`) + Tema Default Terang (*Warm Alabaster*):** Menyematkan multi-resolusi `icon.ico` ke PE header `quayra.exe` tanpa overhead dekoder PNG runtime, serta menjadikan **Mode Terang (`#FAF9F6` + `#C94A22`)** sebagai mode utama dengan dukungan penuh pergantian langsung ke **Mode Gelap (`#141517` + `#DE5A30`)**.

### Diserahkan kepada Implementer (Left to the Builder)
- Pemilihan struktur internal LRU sederhana (cukup `VecDeque<(PathBuf, Image)>` berukuran tetap 32 entri tanpa menambah crate eksternal).
- Detail kurva easing animasi hover ikon di `dock_icon.slint` (selama durasi berkisar `120ms-160ms` dan tidak berjalan terus-menerus saat diam).
- Pemformatan presisi angka desimal kalkulator (memangkas trailing zero seperti `4.000000` menjadi `4`, dan membulatkan floating-point noise seperti `0.1 + 0.2` menjadi `0.3`).

---

## 8. Keputusan yang Mengubah Rancangan Awal (2026-12-24)

### 8.1 Renderer CPU menggantikan Direct3D
Pengukuran pada Ryzen 5 PRO 4650U dengan empat jendela Slint:

| Renderer | Memori privat | Dock tampil |
|---|---|---|
| `femtovg-wgpu` (Direct3D 12) | 527 MB | 13,9 detik |
| `femtovg` (OpenGL) | 279 MB | 7,0 detik |
| `software` | 11 MB | 1,9 detik |

Backend Direct3D membuat perangkat GPU dan mengompilasi shader untuk setiap jendela. Renderer `software` Slint 1.19 mendukung transparansi dan bayangan di Windows, dengan tampilan yang setara. Bagian 3.1, 3.2, dan alasan Direct3D di bagian 4 tidak berlaku lagi.

### 8.2 Menggantikan taskbar Windows
- `taskbar.hide_windows_taskbar = true` (bawaan) menyembunyikan taskbar selama Quayra berjalan. Setelan auto-hide asli dicatat di `%LOCALAPPDATA%\Quayra\taskbar-state` sebelum taskbar disentuh.
- Rilis memakai `panic = "abort"` dan proses bisa dimatikan kapan saja. Karena itu proses kedua, `quayra --watch <pid>`, menunggu proses utama berakhir lalu mengembalikan taskbar. `quayra --restore` melakukan hal yang sama secara manual.
- Bar atas dan Dock memesan ruang layar lewat `ABM_SETPOS`. Aturan "tidak mengubah area kerja" di bagian 6.1 dan 7 hanya berlaku untuk Dock saat `hide_windows_taskbar = false`.
- Ikon tray dibuka lewat tombol di bar atas, yang menampilkan taskbar sampai fokus berpindah.

### 8.3 Dock
- Sembunyi otomatis memakai `SetWinEventHook` pada thread jendela aktif, tanpa polling.
- Pratinjau memakai `DwmRegisterThumbnail`. Windows yang menggambar, jadi Quayra tidak menyimpan gambar jendela.
- Aplikasi Store dibaca dari `shell:AppsFolder` dan dicocokkan lewat AppUserModelID.

### 8.4 Launcher
- **Riwayat clipboard:** teks, gambar, dan letak file (lihat 8.11), maksimal 200 entri dan 2 MB teks, dienkripsi dengan DPAPI di `clipboard.bin`. Format `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`, dan `Clipboard Viewer Ignore` dihormati.
- **Pencarian file:** hanya nama, dari folder pribadi pengguna dan `files.folders`, maksimal 100.000 entri di memori. Pengindeksan seluruh disk tetap di luar cakupan.
- **Quicklinks:** membuka URL di browser. Quayra sendiri tetap tidak membuka koneksi jaringan.
- **Urutan hasil** memakai hitungan pemakaian lokal di `usage.toml`. Teks yang diketik atau disalin tidak pernah dicatat di sana.

### 8.5 Dependensi tambahan
`windows-core 0.58` ditulis sebagai dependensi langsung karena makro `implement` memerlukannya untuk notifikasi volume. Crate ini sudah menjadi bagian dari `windows`.

### 8.6 Ikon tajam
Renderer CPU meregangkan gambar dengan kasar. Karena itu ikon diambil dari daftar gambar 256 px milik Windows, lalu diperkecil sekali dengan filter Lanczos ke ukuran piksel yang benar-benar dipakai. Dock menyiapkan lima ukuran per ikon, dari diam sampai diperbesar penuh.

### 8.7 Bahasa desain
- **Satu dasar netral, satu aksen.** Aksen terakota hanya menandai yang aktif atau dipilih.
- **Permukaan** memakai blur akrilik Windows lewat `SetWindowCompositionAttribute`. Fungsi ini tidak didokumentasikan. Jika tidak tersedia, panel menjadi solid. Backdrop resmi (`DWMWA_SYSTEMBACKDROP_TYPE`) tidak dipakai karena menjadi polos pada jendela yang tidak aktif.
- **Sudut** 8 px mengikuti sudut yang diberikan Windows, sehingga bayangan dan potongannya digambar oleh DWM. Dock memakai jendela blur terpisah di belakangnya, karena jendelanya lebih besar daripada permukaan kacanya.
- **Huruf dan simbol:** Segoe UI Variable dan Segoe Fluent Icons, dengan Segoe UI dan Segoe MDL2 Assets di Windows 10.

### 8.8 Tray
`Shell_NotifyIcon` mengirim ikon ke jendela `Shell_TrayWnd` yang paling depan. Quayra membuat jendela tersembunyi dengan nama itu di depan milik Explorer, mencatat ikonnya, lalu meneruskan setiap pesan. Explorer tetap mutakhir dan mengambil alih saat Quayra berakhir. Permintaan ruang layar (`ABM_QUERYPOS`, `ABM_SETPOS`, `ABM_GETTASKBARPOS`) memakai memori bersama dengan pemilik taskbar, jadi untuk ketiganya taskbar asli dimajukan sebentar.

### 8.9 Notifikasi dan kontrol cepat
- Notifikasi dibaca lewat `UserNotificationListener`. Isinya tidak disimpan. Windows hanya mengizinkan aplikasinya sendiri menindaklanjuti notifikasi, jadi klik membuka aplikasinya.
- Wi-Fi dan Bluetooth lewat `Windows.Devices.Radios`, media lewat `GlobalSystemMediaTransportControlsSessionManager`, kecerahan lewat `IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS`.
- Tidur, mulai ulang, matikan, dan keluar akun butuh klik kedua.

### 8.10 Tombol Windows
Jika dinyalakan, hook keyboard di thread sendiri mengenali ketukan tombol Windows saja. Tombol hanya dibandingkan, tidak pernah dicatat. Bawaannya mati.

### 8.11 Clipboard gambar dan file
Gambar diubah menjadi PNG di thread latar, lalu disimpan terenkripsi satu berkas per gambar di `clips/`, paling banyak 30. Berkas yang tidak lagi dirujuk riwayat dihapus saat riwayat disimpan. Untuk file, hanya letaknya yang disimpan.

### 8.12 Panel kalender dan aktivitas
- Jadwal sholat dihitung dari posisi matahari dengan sudut dan pembulatan Kemenag. Test membandingkannya dengan jadwal resmi enam kota pada tiga tanggal, dengan selisih paling banyak satu menit.
- Bagian tengah bar menampilkan satu hal saja: lagu yang diputar, atau sholat dan acara dalam 20 menit ke depan. Jika tidak ada, bagian itu kosong.

### 8.13 Koneksi jaringan
- Hanya cuaca dan agenda yang memakai internet. Keduanya mati sampai pengguna menyalakannya, dan hanya `os/windows/online.rs` yang boleh membuka koneksi.
- Koneksi memakai WinHTTP dan hanya `https`. `Windows.Web.Http` tidak dipakai karena menolak koneksi ke Open-Meteo yang diterima WinHTTP dan curl.
- Alamat iCal berlaku seperti kata sandi. Karena itu disimpan dengan DPAPI di `calendar.bin` dan tidak pernah muncul di pesan galat.

### 8.14 Waktu layar dan pemantau
- Waktu dihitung saat jendela aktif berganti dan sekali per menit, berhenti saat layar terkunci atau tidak ada masukan selama lima menit.
- Beban CPU, memori, dan jaringan dibaca tiap 1,5 detik, hanya selama panel kontrol terbuka.

### 8.15 Rak, folder, dan sudut layar
- Rak menyimpan letak file di memori saja. Mengeluarkan file memakai `DoDragDrop` milik Windows, sehingga aplikasi tujuan yang menentukan salin atau pindah.
- Folder Dock adalah pin dengan `items`. Folder yang tersisa satu isi kembali menjadi pin biasa.
- Setiap sudut dengan aksi memakai jendela kecil tak terlihat yang menunggu kursor, tanpa polling dan tanpa hook.
