use crate::os::traits::WindowPlacement;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemCommandId {
    ClipboardHistory,
    SearchFiles,
    ArrangeWindow(WindowPlacement),
    LockScreen,
    Sleep,
    RestartWindows,
    ToggleTheme,
    ReloadConfig,
    EditConfig,
    ClearClipboardHistory,
    OpenSettings,
    QuitQuayra,
}

impl SystemCommandId {
    pub fn requires_confirmation(self) -> bool {
        matches!(
            self,
            Self::Sleep | Self::RestartWindows | Self::QuitQuayra | Self::ClearClipboardHistory
        )
    }

    pub fn is_quayra_brand(self) -> bool {
        matches!(
            self,
            Self::ToggleTheme
                | Self::ReloadConfig
                | Self::EditConfig
                | Self::OpenSettings
                | Self::QuitQuayra
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemCommandDef {
    pub id: SystemCommandId,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub keywords: &'static str,
}

const BUILTIN_COMMANDS: &[SystemCommandDef] = &[
    SystemCommandDef {
        id: SystemCommandId::ClipboardHistory,
        title: "Riwayat Clipboard",
        subtitle: "Cari dan tempel teks yang pernah disalin",
        keywords: "clipboard history copy paste salin tempel",
    },
    SystemCommandDef {
        id: SystemCommandId::SearchFiles,
        title: "Cari File",
        subtitle: "Cari file dan folder berdasarkan nama",
        keywords: "file search folder dokumen cari berkas",
    },
    SystemCommandDef {
        id: SystemCommandId::OpenSettings,
        title: "Pengaturan Quayra",
        subtitle: "Atur Dock, bar atas, dan taskbar",
        keywords: "settings preferences options konfigurasi setelan menu bar dock",
    },
    SystemCommandDef {
        id: SystemCommandId::LockScreen,
        title: "Lock Screen",
        subtitle: "Kunci sesi Windows sekarang",
        keywords: "lock kunci layar screen workstation",
    },
    SystemCommandDef {
        id: SystemCommandId::Sleep,
        title: "Sleep",
        subtitle: "Tidurkan PC ke mode hemat daya",
        keywords: "sleep tidur suspend standby",
    },
    SystemCommandDef {
        id: SystemCommandId::RestartWindows,
        title: "Restart Windows",
        subtitle: "Mulai ulang sistem operasi Windows",
        keywords: "restart reboot mulai ulang",
    },
    SystemCommandDef {
        id: SystemCommandId::ToggleTheme,
        title: "Toggle Theme (Terang / Gelap)",
        subtitle: "Ganti mode warna Warm Alabaster / Carbon Ink",
        keywords: "theme tema terang gelap light dark mode warna",
    },
    SystemCommandDef {
        id: SystemCommandId::ReloadConfig,
        title: "Reload Quayra Config",
        subtitle: "Muat ulang config.toml dan segarkan daftar aplikasi",
        keywords: "reload config refresh muat ulang konfigurasi",
    },
    SystemCommandDef {
        id: SystemCommandId::QuitQuayra,
        title: "Quit Quayra",
        subtitle: "Tutup proses Quayra sepenuhnya",
        keywords: "quit exit close keluar tutup quayra",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::LeftHalf),
        title: "Jendela: Setengah Kiri",
        subtitle: "Tempatkan jendela aktif di sisi kiri layar",
        keywords: "window left half snap kiri",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::RightHalf),
        title: "Jendela: Setengah Kanan",
        subtitle: "Tempatkan jendela aktif di sisi kanan layar",
        keywords: "window right half snap kanan",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::TopHalf),
        title: "Jendela: Setengah Atas",
        subtitle: "Tempatkan jendela aktif di bagian atas layar",
        keywords: "window top half snap atas",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::BottomHalf),
        title: "Jendela: Setengah Bawah",
        subtitle: "Tempatkan jendela aktif di bagian bawah layar",
        keywords: "window bottom half snap bawah",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::Maximize),
        title: "Jendela: Maksimalkan",
        subtitle: "Penuhi layar dengan jendela aktif",
        keywords: "window maximize full besar",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::Center),
        title: "Jendela: Tengah",
        subtitle: "Pindahkan jendela aktif ke tengah layar",
        keywords: "window center middle tengah",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::Restore),
        title: "Jendela: Pulihkan",
        subtitle: "Kembalikan ukuran sebelum dimaksimalkan",
        keywords: "window restore pulihkan kembali",
    },
    SystemCommandDef {
        id: SystemCommandId::EditConfig,
        title: "Edit config.toml",
        subtitle: "Buka berkas konfigurasi untuk quicklinks dan snippets",
        keywords: "edit config quicklink snippet konfigurasi buka",
    },
    SystemCommandDef {
        id: SystemCommandId::ClearClipboardHistory,
        title: "Hapus Riwayat Clipboard",
        subtitle: "Hapus semua teks yang tersimpan",
        keywords: "clear clipboard history hapus bersihkan",
    },
];

pub fn builtin_system_commands() -> &'static [SystemCommandDef] {
    BUILTIN_COMMANDS
}
