#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemCommandId {
    LockScreen,
    Sleep,
    RestartWindows,
    ToggleTheme,
    ReloadConfig,
    OpenSettings,
    QuitQuayra,
}

impl SystemCommandId {
    pub fn requires_confirmation(self) -> bool {
        matches!(self, Self::Sleep | Self::RestartWindows | Self::QuitQuayra)
    }

    pub fn is_quayra_brand(self) -> bool {
        matches!(
            self,
            Self::ToggleTheme | Self::ReloadConfig | Self::OpenSettings | Self::QuitQuayra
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
        id: SystemCommandId::OpenSettings,
        title: "Pengaturan Quayra",
        subtitle: "Atur ikon bar atas dan indikator Dock",
        keywords: "settings preferences options konfigurasi setelan menu bar dock",
    },
];

pub fn builtin_system_commands() -> &'static [SystemCommandDef] {
    BUILTIN_COMMANDS
}
