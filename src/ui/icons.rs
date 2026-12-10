/// Icon set supporting JetBrainsMono Nerd Font (default) with plain Unicode/ASCII fallback.
#[derive(Debug, Clone, Copy)]
pub struct Icons {
    pub perf: &'static str,
    pub apps: &'static str,
    pub cpu: &'static str,
    pub memory: &'static str,
    pub gpu: &'static str,
    pub disk: &'static str,
    pub net_wired: &'static str,
    pub net_wifi: &'static str,
    pub net_other: &'static str,
    pub chevron_down: &'static str,
    pub chevron_right: &'static str,
    pub app_item: &'static str,
    pub proc_item: &'static str,
    pub search: &'static str,
    pub play: &'static str,
    pub pause: &'static str,
    pub stop: &'static str,
    pub kill: &'static str,
    pub signal: &'static str,
    pub details: &'static str,
    pub theme: &'static str,
    pub help: &'static str,
    pub sidebar: &'static str,
    pub temp: &'static str,
    pub power: &'static str,
    pub uptime: &'static str,
    pub warn: &'static str,
}

impl Icons {
    pub fn for_config(nerd_font: bool) -> Self {
        if nerd_font {
            Self::nerd()
        } else {
            Self::plain()
        }
    }

    pub const fn nerd() -> Self {
        Self {
            perf: "",
            apps: "",
            cpu: "",
            memory: "",
            gpu: "",
            disk: "",
            net_wired: "",
            net_wifi: "",
            net_other: "",
            chevron_down: "",
            chevron_right: "",
            app_item: "",
            proc_item: "",
            search: "",
            play: "",
            pause: "",
            stop: "",
            kill: "",
            signal: "",
            details: "",
            theme: "",
            help: "",
            sidebar: "",
            temp: "",
            power: "",
            uptime: "",
            warn: "",
        }
    }

    pub const fn plain() -> Self {
        Self {
            perf: "◈",
            apps: "▤",
            cpu: "CPU",
            memory: "MEM",
            gpu: "GPU",
            disk: "DSK",
            net_wired: "ETH",
            net_wifi: "WFI",
            net_other: "NET",
            chevron_down: "▾",
            chevron_right: "▸",
            app_item: "▪",
            proc_item: "•",
            search: "/",
            play: "▶",
            pause: "⏸",
            stop: "■",
            kill: "✕",
            signal: "⚡",
            details: "i",
            theme: "◐",
            help: "?",
            sidebar: "☰",
            temp: "T",
            power: "W",
            uptime: "◷",
            warn: "!",
        }
    }
}
