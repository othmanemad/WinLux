mod catalog;
mod deploy;
mod model;
mod sysprobe;

use catalog::{load_catalog, winlux_logo_png_bytes, DistroEntry};
use deploy::{
    deploy_distro, deploy_iso_distro, launch_distro, repair_desktop_shortcut, uninstall_distro,
    DeployEvent,
};
use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, Margin, RichText, Stroke, TextureHandle, Vec2,
};
use model::{
    detect_script_interpreter, InstallMode, InstallSourceKind, IsoBootPreset, IsoProbeInfo,
    PostInstallRunAs, WinLuxState,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use sysprobe::{
    disable_fast_startup, probe_bundle_dir, probe_iso_file, probe_system, BundleArtifacts,
    SystemSnapshot,
};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

// Deep Slate Palette
const COL_SIDEBAR: Color32 = Color32::from_rgb(21, 24, 32); // #151820
const COL_CANVAS: Color32 = Color32::from_rgb(27, 31, 39); // #1B1F27
const COL_CARD: Color32 = Color32::from_rgb(35, 41, 52); // #232934
const COL_ELEVATED: Color32 = Color32::from_rgb(42, 50, 65); // #2A3241
const COL_BORDER: Color32 = Color32::from_rgb(51, 60, 75); // #333C4B
const COL_PRIMARY: Color32 = Color32::from_rgb(56, 189, 248); // #38BDF8
const COL_PRIMARY_BG: Color32 = Color32::from_rgb(22, 58, 79);
const COL_SUCCESS: Color32 = Color32::from_rgb(34, 197, 94); // #22C55E
const COL_SUCCESS_BG: Color32 = Color32::from_rgb(20, 66, 42);
const COL_WARNING: Color32 = Color32::from_rgb(245, 158, 11); // #F59E0B
const COL_WARNING_BG: Color32 = Color32::from_rgb(66, 47, 18);
const COL_DANGER: Color32 = Color32::from_rgb(239, 68, 68); // #EF4444
const COL_DANGER_BG: Color32 = Color32::from_rgb(72, 26, 30);
const COL_TEXT: Color32 = Color32::from_rgb(226, 232, 240); // #E2E8F0
const COL_MUTED: Color32 = Color32::from_rgb(148, 163, 184); // #94A3B8

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Dashboard,
    Install,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardStep {
    SelectDistro,
    Configure,
    ReviewAndInstall,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

struct ToastMsg {
    kind: ToastKind,
    text: String,
}

struct WinLuxApp {
    tab: NavTab,
    step: WizardStep,
    catalog: Vec<DistroEntry>,
    selected_idx: usize,
    search: String,
    family_filter: String,
    bundle_dir_input: String,
    custom_grub_efi_input: String,
    artifacts: BundleArtifacts,
    iso_info: IsoProbeInfo,
    state: WinLuxState,
    snapshot: SystemSnapshot,
    icons: HashMap<String, TextureHandle>,
    logo_tex: Option<TextureHandle>,
    deploy_rx: Option<Receiver<DeployEvent>>,
    installing: bool,
    install_succeeded: bool,
    progress: f32,
    progress_label: String,
    logs: Vec<String>,
    toast: Option<ToastMsg>,
    confirm_launch_idx: Option<usize>,
    confirm_uninstall_idx: Option<usize>,
}

impl WinLuxApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_theme(&cc.egui_ctx);
        let catalog = load_catalog();
        let snapshot = probe_system();
        let first = catalog.first().cloned().unwrap_or(DistroEntry {
            id: "custom".to_string(),
            name: "Custom Linux Image".to_string(),
            tagline: "Boot any Linux .iso or WinLux .img.zst bundle".to_string(),
            family: "custom".to_string(),
            desktop: "User-Defined".to_string(),
            accent_rgb: [139, 92, 246],
            min_gib: 12,
            recommended_gib: 32,
            icon_file: "custom.ico".to_string(),
            default_hostname: "winlux-linux".to_string(),
            secure_boot_supported: true,
            download_url: String::new(),
            notes: String::new(),
        });

        let mut state = WinLuxState::for_distro(
            &first.id,
            &first.name,
            &first.default_hostname,
            first.recommended_gib,
        );
        if let Some(vol) = snapshot
            .volumes
            .iter()
            .find(|v| v.is_system)
            .or_else(|| snapshot.volumes.first())
        {
            state.target_drive = vol.letter.clone();
            state.host_uuid = vol.uuid.clone();
            state.install_folder = format!("{}:\\WinLux\\{}", vol.letter, state.distro_id);
        }

        let mut icons = HashMap::new();
        for entry in &catalog {
            if let Some(tex) = load_png_texture(
                &cc.egui_ctx,
                &format!("icon_{}", entry.id),
                entry.icon_png_bytes(),
            ) {
                icons.insert(entry.id.clone(), tex);
            }
        }
        let logo_tex = load_png_texture(&cc.egui_ctx, "winlux_logo", winlux_logo_png_bytes());

        let mut iso_info = IsoProbeInfo::default();
        iso_info.external_grub_efi = sysprobe::find_bundled_grub_efi();

        Self {
            tab: NavTab::Dashboard,
            step: WizardStep::SelectDistro,
            catalog,
            selected_idx: 0,
            search: String::new(),
            family_filter: "all".to_string(),
            bundle_dir_input: String::new(),
            custom_grub_efi_input: String::new(),
            artifacts: BundleArtifacts::default(),
            iso_info,
            state,
            snapshot,
            icons,
            logo_tex,
            deploy_rx: None,
            installing: false,
            install_succeeded: false,
            progress: 0.0,
            progress_label: String::new(),
            logs: Vec::new(),
            toast: None,
            confirm_launch_idx: None,
            confirm_uninstall_idx: None,
        }
    }

    fn set_toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.toast = Some(ToastMsg {
            kind,
            text: text.into(),
        });
    }

    fn selected_entry(&self) -> &DistroEntry {
        &self.catalog[self.selected_idx.min(self.catalog.len().saturating_sub(1))]
    }

    fn select_distro(&mut self, idx: usize) {
        self.selected_idx = idx;
        let e = self.catalog[idx].clone();
        self.state.distro_id = e.id.clone();
        self.state.distro_name = e.name.clone();
        self.state.hostname = e.default_hostname.clone();
        self.state.size_gib = e.recommended_gib;
        self.state.install_folder = format!("{}:\\WinLux\\{}", self.state.target_drive, e.id);
    }

    fn refresh_system(&mut self) {
        let prev_drive = self.state.target_drive.clone();
        self.snapshot = probe_system();
        if let Some(v) = self
            .snapshot
            .volumes
            .iter()
            .find(|v| v.letter == prev_drive)
            .or_else(|| self.snapshot.volumes.iter().find(|v| v.is_system))
            .or_else(|| self.snapshot.volumes.first())
        {
            self.state.target_drive = v.letter.clone();
            self.state.host_uuid = v.uuid.clone();
        }
        self.confirm_launch_idx = None;
        self.confirm_uninstall_idx = None;
        self.set_toast(ToastKind::Info, "System drives, firmware status, and installed distros refreshed.");
    }

    fn rescan_iso(&mut self) {
        let custom_efi = if self.custom_grub_efi_input.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(self.custom_grub_efi_input.trim()))
        };
        let path = PathBuf::from(self.state.iso_source_path.trim());
        self.iso_info = probe_iso_file(&path, custom_efi.as_deref());
        if let Some(det_id) = self.iso_info.detected_distro_id.clone() {
            if let Some(idx) = self.catalog.iter().position(|e| e.id == det_id) {
                self.select_distro(idx);
                self.set_toast(
                    ToastKind::Success,
                    format!(
                        "Detected {} ISO ({:.2} GiB) — preset: {}.",
                        self.catalog[idx].name,
                        self.iso_info.size_gib(),
                        self.effective_iso_preset().label()
                    ),
                );
            }
        } else if self.iso_info.iso_path.is_file() {
            self.set_toast(
                ToastKind::Info,
                format!(
                    "Loaded ISO ({:.2} GiB). Choose the matching distro card or boot preset.",
                    self.iso_info.size_gib()
                ),
            );
        }
    }

    fn effective_iso_preset(&self) -> IsoBootPreset {
        match self.state.iso_boot_preset {
            IsoBootPreset::Auto => {
                if self.iso_info.has_loopback_cfg {
                    IsoBootPreset::LoopbackCfg
                } else if self.iso_info.detected_preset != IsoBootPreset::Auto {
                    self.iso_info.detected_preset
                } else {
                    IsoBootPreset::LoopbackCfg
                }
            }
            other => other,
        }
    }

    fn source_is_ready(&self) -> bool {
        match self.state.source_kind {
            InstallSourceKind::Iso => self.iso_info.is_ready(),
            InstallSourceKind::Bundle => self.artifacts.is_ready(),
        }
    }

    fn poll_deploy(&mut self) {
        let mut events = Vec::new();
        if let Some(rx) = &self.deploy_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        let mut finished = false;
        for ev in events {
            match ev {
                DeployEvent::Progress { frac, label } => {
                    self.progress = frac;
                    self.progress_label = label;
                }
                DeployEvent::Log(line) => self.logs.push(line),
                DeployEvent::Finished(meta) => {
                    self.set_toast(
                        ToastKind::Success,
                        format!("{} is ready! Desktop shortcut created.", meta.distro_name),
                    );
                    self.snapshot.installed.push(meta);
                    self.installing = false;
                    self.install_succeeded = true;
                    finished = true;
                }
                DeployEvent::Failed(msg) => {
                    self.set_toast(ToastKind::Error, format!("Install failed: {msg}"));
                    self.installing = false;
                    self.install_succeeded = false;
                    finished = true;
                }
            }
        }
        if finished {
            self.deploy_rx = None;
        }
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if let Some(logo) = &self.logo_tex {
                ui.add(egui::Image::new(logo).fit_to_exact_size(Vec2::splat(36.0)));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("WinLux").size(19.0).strong().color(Color32::WHITE));
                    pill_badge(ui, &format!("v{APP_VERSION}"), COL_PRIMARY, COL_PRIMARY_BG);
                });
                ui.label(RichText::new("Linux on Windows").size(11.0).color(COL_MUTED));
            });
        });

        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);

        let installed_count = self.snapshot.installed.len();
        let nav_items = [
            (NavTab::Dashboard, "Installed Distros", Some(installed_count)),
            (NavTab::Install, "Install Distro", None),
            (NavTab::Settings, "Settings & Tools", None),
        ];

        for (tab, label, count) in nav_items {
            let active = self.tab == tab;
            let fill = if active { COL_PRIMARY_BG } else { Color32::TRANSPARENT };
            let stroke = if active {
                Stroke::new(1.0_f32, COL_PRIMARY)
            } else {
                Stroke::NONE
            };
            let resp = egui::Frame::new()
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let dot_col = if active { COL_PRIMARY } else { COL_BORDER };
                        let (r, _) = ui.allocate_exact_size(Vec2::new(4.0, 16.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 2.0, dot_col);
                        ui.label(
                            RichText::new(label)
                                .size(13.5)
                                .strong()
                                .color(if active { Color32::WHITE } else { COL_TEXT }),
                        );
                        if let Some(n) = count {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let (fg, bg) = if n > 0 {
                                    (COL_PRIMARY, Color32::from_rgb(20, 44, 60))
                                } else {
                                    (COL_MUTED, COL_ELEVATED)
                                };
                                pill_badge(ui, &n.to_string(), fg, bg);
                            });
                        }
                    });
                })
                .response;
            if resp.interact(egui::Sense::click()).clicked() {
                self.tab = tab;
                self.confirm_launch_idx = None;
                self.confirm_uninstall_idx = None;
            }
            ui.add_space(4.0);
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(COL_CARD)
                .stroke(Stroke::new(1.0_f32, COL_BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("SYSTEM HEALTH").size(10.0).strong().color(COL_MUTED));
                    ui.add_space(4.0);
                    let mode_str = if self.snapshot.is_windows { "Windows Live" } else { "Linux Preview" };
                    health_row(ui, "Mode", mode_str, if self.snapshot.is_windows { COL_PRIMARY } else { COL_MUTED });
                    let (sb_txt, sb_col) = if self.snapshot.secure_boot_enabled {
                        ("ON (Check)", COL_WARNING)
                    } else {
                        ("OFF", COL_SUCCESS)
                    };
                    health_row(ui, "Secure Boot", sb_txt, sb_col);
                    let (fs_txt, fs_col) = match self.snapshot.fast_startup_enabled {
                        Some(true) => ("ON (Warn)", COL_WARNING),
                        Some(false) => ("OFF", COL_SUCCESS),
                        None => ("Unknown", COL_MUTED),
                    };
                    health_row(ui, "Fast Startup", fs_txt, fs_col);
                    ui.add_space(6.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Re-scan System").size(11.5))
                                .fill(COL_ELEVATED)
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(ui.available_width(), 26.0)),
                        )
                        .clicked()
                    {
                        self.refresh_system();
                    }
                });
        });
    }

    fn render_dashboard(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.heading(RichText::new("Installed Linux Distros").size(23.0).strong().color(Color32::WHITE));
                ui.label(
                    RichText::new("Launch any distro with a one-shot UEFI reboot — Windows always stays your default OS.")
                        .size(12.5)
                        .color(COL_MUTED),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let cta = egui::Button::new(RichText::new("+ Install Distro").strong().color(Color32::WHITE))
                    .fill(COL_PRIMARY_BG)
                    .stroke(Stroke::new(1.0_f32, COL_PRIMARY))
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(138.0, 36.0));
                if ui.add(cta).clicked() {
                    self.tab = NavTab::Install;
                    self.step = WizardStep::SelectDistro;
                    self.install_succeeded = false;
                }
            });
        });
        ui.add_space(16.0);

        if self.snapshot.installed.is_empty() {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(22.0);
                    if let Some(logo) = &self.logo_tex {
                        ui.add(egui::Image::new(logo).fit_to_exact_size(Vec2::splat(52.0)));
                        ui.add_space(10.0);
                    }
                    ui.label(RichText::new("No Linux distros installed yet").size(19.0).strong().color(Color32::WHITE));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Boot a standard Linux .iso image or import a persistent WinLux .img.zst bundle — without repartitioning.")
                            .size(13.0)
                            .color(COL_MUTED),
                    );
                    ui.add_space(22.0);
                });

                // 3-step How It Works strip
                ui.columns(3, |cols| {
                    how_it_works_step(
                        &mut cols[0],
                        "1",
                        "Pick a Linux Image",
                        "Select any distro .iso file (most common) or a WinLux .img.zst bundle.",
                    );
                    how_it_works_step(
                        &mut cols[1],
                        "2",
                        "Zero-Touch UEFI Setup",
                        "WinLux writes an isolated boot entry and adds itself last — Windows stays default.",
                    );
                    how_it_works_step(
                        &mut cols[2],
                        "3",
                        "Launch from Desktop",
                        "Double-click the distro's Desktop icon for a one-shot reboot into Linux.",
                    );
                });

                ui.vertical_centered(|ui| {
                    ui.add_space(22.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Install a Linux Distro →")
                                    .size(14.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(COL_PRIMARY_BG)
                            .stroke(Stroke::new(1.2_f32, COL_PRIMARY))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(220.0, 42.0)),
                        )
                        .clicked()
                    {
                        self.tab = NavTab::Install;
                        self.step = WizardStep::SelectDistro;
                        self.install_succeeded = false;
                    }
                    ui.add_space(18.0);
                });
            });
            return;
        }

        let installed = self.snapshot.installed.clone();
        let mut to_remove: Option<usize> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, info) in installed.iter().enumerate() {
                card_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(tex) = self
                            .icons
                            .get(&info.distro_id)
                            .or_else(|| self.icons.get("custom"))
                        {
                            ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(48.0)));
                        }
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&info.distro_name).size(16.5).strong().color(Color32::WHITE));
                                let (fg, bg) = match info.source_kind {
                                    InstallSourceKind::Iso => (COL_PRIMARY, COL_PRIMARY_BG),
                                    InstallSourceKind::Bundle => (COL_SUCCESS, COL_SUCCESS_BG),
                                };
                                pill_badge(ui, info.source_kind.short_badge(), fg, bg);
                                if info.mode == InstallMode::DedicatedDrive {
                                    let lbl = match info.dedicated_disk_number {
                                        Some(n) => format!("Dedicated Disk {n}"),
                                        None => "Dedicated Disk".to_string(),
                                    };
                                    pill_badge(ui, &lbl, COL_WARNING, COL_WARNING_BG);
                                }
                                if let Some(script_name) = &info.post_install_script {
                                    pill_badge(
                                        ui,
                                        &format!("Script: {script_name}"),
                                        COL_MUTED,
                                        COL_ELEVATED,
                                    );
                                }
                            });
                            ui.label(
                                RichText::new(format!(
                                    "{}  •  {} GiB ({})  •  {}",
                                    info.install_dir, info.size_gib, info.root_fs, info.efi_dir
                                ))
                                .size(11.5)
                                .color(COL_MUTED),
                            );
                            if let Some(iso_p) = &info.iso_path {
                                ui.label(RichText::new(format!("ISO: {iso_p}")).size(11.0).color(COL_MUTED));
                            }
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // Uninstall with inline confirm
                            if self.confirm_uninstall_idx == Some(i) {
                                if ui.button("Cancel").clicked() {
                                    self.confirm_uninstall_idx = None;
                                }
                                let confirm_del = egui::Button::new(
                                    RichText::new("Confirm Delete?").strong().color(Color32::WHITE),
                                )
                                .fill(COL_DANGER_BG)
                                .stroke(Stroke::new(1.0_f32, COL_DANGER));
                                if ui.add(confirm_del).clicked() {
                                    self.confirm_uninstall_idx = None;
                                    match uninstall_distro(info) {
                                        Ok(msg) => {
                                            self.set_toast(ToastKind::Success, msg);
                                            if self.snapshot.is_windows {
                                                to_remove = Some(i);
                                            }
                                        }
                                        Err(e) => {
                                            self.set_toast(ToastKind::Error, format!("Uninstall error: {e:#}"));
                                        }
                                    }
                                }
                            } else {
                                if ui.button("Uninstall").clicked() {
                                    self.confirm_uninstall_idx = Some(i);
                                    self.confirm_launch_idx = None;
                                }
                                if ui.button("Desktop Icon").clicked() {
                                    match repair_desktop_shortcut(info) {
                                        Ok(msg) => self.set_toast(ToastKind::Success, msg),
                                        Err(e) => {
                                            self.set_toast(ToastKind::Error, format!("Shortcut error: {e:#}"));
                                        }
                                    }
                                }
                            }

                            // Launch with inline confirm
                            if self.confirm_launch_idx == Some(i) {
                                if ui.button("Cancel").clicked() {
                                    self.confirm_launch_idx = None;
                                }
                                let confirm_rb = egui::Button::new(
                                    RichText::new("Confirm Reboot?").strong().color(Color32::WHITE),
                                )
                                .fill(COL_SUCCESS_BG)
                                .stroke(Stroke::new(1.0_f32, COL_SUCCESS));
                                if ui.add(confirm_rb).clicked() {
                                    self.confirm_launch_idx = None;
                                    match launch_distro(info) {
                                        Ok(msg) => self.set_toast(ToastKind::Info, msg),
                                        Err(e) => {
                                            self.set_toast(ToastKind::Error, format!("Launch error: {e:#}"));
                                        }
                                    }
                                }
                            } else if self.confirm_uninstall_idx != Some(i) {
                                let launch_btn = egui::Button::new(
                                    RichText::new("Launch").strong().color(Color32::WHITE),
                                )
                                .fill(COL_SUCCESS_BG)
                                .stroke(Stroke::new(1.0_f32, COL_SUCCESS));
                                if ui.add(launch_btn).clicked() {
                                    self.confirm_launch_idx = Some(i);
                                    self.confirm_uninstall_idx = None;
                                }
                            }
                        });
                    });
                });
                ui.add_space(8.0);
            }
        });

        if let Some(idx) = to_remove {
            self.snapshot.installed.remove(idx);
        }
    }

    fn render_install_wizard(&mut self, ui: &mut egui::Ui) {
        ui.heading(RichText::new("Install a Linux Distro").size(22.0).strong().color(Color32::WHITE));
        ui.add_space(6.0);

        // Left-to-right visual stepper
        card_frame().inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let steps = [
                    (WizardStep::SelectDistro, "1", "Distro & Source"),
                    (WizardStep::Configure, "2", "Storage & Options"),
                    (WizardStep::ReviewAndInstall, "3", "Review & Install"),
                ];
                let current_idx = match self.step {
                    WizardStep::SelectDistro => 0,
                    WizardStep::Configure => 1,
                    WizardStep::ReviewAndInstall => 2,
                };
                for (idx, (st, num, title)) in steps.iter().enumerate() {
                    let active = idx == current_idx;
                    let done = idx < current_idx;
                    let (fg, bg) = if active {
                        (Color32::WHITE, COL_PRIMARY_BG)
                    } else if done {
                        (COL_SUCCESS, COL_SUCCESS_BG)
                    } else {
                        (COL_MUTED, COL_ELEVATED)
                    };
                    let badge_txt = if done { "✓" } else { num };
                    let clicked = ui
                        .horizontal(|ui| {
                            let b = egui::Button::new(RichText::new(badge_txt).size(11.5).strong().color(fg))
                                .fill(bg)
                                .stroke(Stroke::new(1.0_f32, if active { COL_PRIMARY } else if done { COL_SUCCESS } else { COL_BORDER }))
                                .corner_radius(CornerRadius::same(12))
                                .min_size(Vec2::splat(24.0));
                            let r1 = ui.add(b);
                            let r2 = ui.add(
                                egui::Label::new(
                                    RichText::new(*title)
                                        .size(13.0)
                                        .strong()
                                        .color(if active { Color32::WHITE } else if done { COL_TEXT } else { COL_MUTED }),
                                )
                                .sense(egui::Sense::click()),
                            );
                            r1.clicked() || r2.clicked()
                        })
                        .inner;
                    if clicked && !self.installing {
                        self.step = *st;
                    }
                    if idx < 2 {
                        ui.add_space(6.0);
                        ui.label(RichText::new("→").color(COL_BORDER).size(14.0));
                        ui.add_space(6.0);
                    }
                }
            });
        });
        ui.add_space(10.0);

        match self.step {
            WizardStep::SelectDistro => self.render_step_select(ui),
            WizardStep::Configure => self.render_step_configure(ui),
            WizardStep::ReviewAndInstall => self.render_step_review(ui),
        }
    }

    fn render_step_select(&mut self, ui: &mut egui::Ui) {
        // Search + family filter pills
        ui.horizontal(|ui| {
            ui.label(RichText::new("Search:").color(COL_MUTED));
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .desired_width(210.0)
                    .hint_text("Ubuntu, Arch, CachyOS..."),
            );
            ui.add_space(10.0);
            for (fam, lbl) in [
                ("all", "All"),
                ("arch", "Arch"),
                ("debian", "Debian"),
                ("fedora", "Fedora"),
                ("custom", "Custom"),
            ] {
                let active = self.family_filter == fam;
                let btn = egui::Button::new(
                    RichText::new(lbl)
                        .size(12.0)
                        .color(if active { Color32::WHITE } else { COL_MUTED }),
                )
                .fill(if active { COL_PRIMARY_BG } else { COL_CARD })
                .stroke(Stroke::new(1.0_f32, if active { COL_PRIMARY } else { COL_BORDER }))
                .corner_radius(CornerRadius::same(12));
                if ui.add(btn).clicked() {
                    self.family_filter = fam.to_string();
                }
            }
        });
        ui.add_space(8.0);

        let q = self.search.to_ascii_lowercase();
        let fam = self.family_filter.clone();
        let matches: Vec<usize> = self
            .catalog
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let fam_ok = fam == "all" || e.family.eq_ignore_ascii_case(&fam);
                let q_ok = q.is_empty()
                    || e.name.to_ascii_lowercase().contains(&q)
                    || e.family.to_ascii_lowercase().contains(&q)
                    || e.tagline.to_ascii_lowercase().contains(&q);
                fam_ok && q_ok
            })
            .map(|(i, _)| i)
            .collect();

        let mut pick: Option<usize> = None;
        egui::ScrollArea::vertical().max_height(265.0).show(ui, |ui| {
            let card_w = ((ui.available_width() - 14.0) / 2.0).max(260.0);
            egui::Grid::new("distro_grid")
                .num_columns(2)
                .spacing([10.0, 10.0])
                .show(ui, |ui| {
                    for (pos, &idx) in matches.iter().enumerate() {
                        let e = &self.catalog[idx];
                        let selected = idx == self.selected_idx;
                        let accent = Color32::from_rgb(e.accent_rgb[0], e.accent_rgb[1], e.accent_rgb[2]);
                        let bg = if selected {
                            Color32::from_rgb(
                                (accent.r() as u16 / 7 + 30) as u8,
                                (accent.g() as u16 / 7 + 35) as u8,
                                (accent.b() as u16 / 7 + 44) as u8,
                            )
                        } else {
                            COL_CARD
                        };
                        let frame = egui::Frame::new()
                            .fill(bg)
                            .stroke(Stroke::new(
                                if selected { 1.8_f32 } else { 1.0_f32 },
                                if selected { accent } else { COL_BORDER },
                            ))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(11));
                        let resp = frame
                            .show(ui, |ui| {
                                ui.set_min_size(Vec2::new(card_w, 72.0));
                                ui.set_max_width(card_w);
                                ui.horizontal(|ui| {
                                    if let Some(tex) = self.icons.get(&e.id) {
                                        ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(44.0)));
                                    }
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&e.name).size(14.5).strong().color(Color32::WHITE));
                                            let pill_bg = Color32::from_rgb(
                                                (accent.r() as u16 / 5 + 24) as u8,
                                                (accent.g() as u16 / 5 + 26) as u8,
                                                (accent.b() as u16 / 5 + 32) as u8,
                                            );
                                            pill_badge(ui, &e.desktop, accent, pill_bg);
                                        });
                                        ui.label(RichText::new(&e.tagline).size(11.5).color(COL_TEXT));
                                        ui.label(
                                            RichText::new(format!("Rec: {} GiB  •  Family: {}", e.recommended_gib, e.family))
                                                .size(10.5)
                                                .color(COL_MUTED),
                                        );
                                    });
                                });
                            })
                            .response;
                        if resp.interact(egui::Sense::click()).clicked() {
                            pick = Some(idx);
                        }
                        if pos % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
        });
        if let Some(idx) = pick {
            self.select_distro(idx);
        }

        ui.add_space(10.0);

        // Installation Source Card
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Installation Source").size(14.5).strong().color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let bundle_active = self.state.source_kind == InstallSourceKind::Bundle;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("WinLux Bundle (.img.zst)")
                                    .size(12.0)
                                    .color(if bundle_active { Color32::WHITE } else { COL_MUTED }),
                            )
                            .fill(if bundle_active { COL_PRIMARY_BG } else { COL_ELEVATED })
                            .stroke(Stroke::new(1.0_f32, if bundle_active { COL_PRIMARY } else { COL_BORDER }))
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        self.state.source_kind = InstallSourceKind::Bundle;
                    }
                    let iso_active = self.state.source_kind == InstallSourceKind::Iso;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("ISO Image (.iso) — Most Common")
                                    .size(12.0)
                                    .strong()
                                    .color(if iso_active { Color32::WHITE } else { COL_MUTED }),
                            )
                            .fill(if iso_active { COL_PRIMARY_BG } else { COL_ELEVATED })
                            .stroke(Stroke::new(1.0_f32, if iso_active { COL_PRIMARY } else { COL_BORDER }))
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        self.state.source_kind = InstallSourceKind::Iso;
                    }
                });
            });
            ui.add_space(6.0);

            match self.state.source_kind {
                InstallSourceKind::Iso => {
                    ui.label(
                        RichText::new("Select any official Linux .iso (Ubuntu, Mint, Fedora, Arch, CachyOS, Debian). WinLux sets up a UEFI GRUB loopback boot entry.")
                            .size(11.5)
                            .color(COL_MUTED),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.state.iso_source_path)
                                .desired_width((ui.available_width() - 180.0).max(260.0))
                                .hint_text("e.g. C:\\Users\\You\\Downloads\\ubuntu-24.04-desktop-amd64.iso"),
                        );
                        if edit.changed() {
                            self.rescan_iso();
                        }
                        if ui.button("Scan").clicked() {
                            self.rescan_iso();
                        }
                        #[cfg(windows)]
                        if ui.button("Browse .iso...").clicked() {
                            if let Some(file) = rfd::FileDialog::new()
                                .add_filter("Linux ISO Image", &["iso", "ISO"])
                                .pick_file()
                            {
                                self.state.iso_source_path = file.to_string_lossy().to_string();
                                self.rescan_iso();
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let file_ok = self.iso_info.iso_path.is_file() && self.iso_info.file_size_bytes > 0;
                        let size_lbl = if file_ok {
                            format!("ISO File ({:.2} GiB)", self.iso_info.size_gib())
                        } else {
                            "ISO File".to_string()
                        };
                        status_badge(ui, &size_lbl, file_ok);
                        let preset_lbl = format!("Preset: {}", self.effective_iso_preset().label());
                        status_badge(ui, &preset_lbl, file_ok);
                        if !self.iso_info.volume_label.is_empty() {
                            status_badge(ui, &format!("Label: {}", self.iso_info.volume_label), true);
                        }
                        let grub_ok = self.iso_info.external_grub_efi.is_some()
                            || self.iso_info.efi_loader_in_iso.is_some()
                            || !self.snapshot.is_windows;
                        let grub_lbl = if self.iso_info.external_grub_efi.is_some() {
                            "GRUB EFI (standalone)"
                        } else if self.iso_info.efi_loader_in_iso.is_some() {
                            "GRUB EFI (from ISO)"
                        } else if !self.snapshot.is_windows {
                            "GRUB EFI (preview)"
                        } else {
                            "GRUB EFI (missing)"
                        };
                        status_badge(ui, grub_lbl, grub_ok);
                    });

                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(
                        RichText::new("Optional: Custom NTFS GRUB EFI (winlux-grubx64.efi)")
                            .size(11.5)
                            .color(COL_MUTED),
                    )
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Supply a standalone NTFS-capable GRUB EFI binary if the ISO's own EFI loader lacks ntfs/loopback modules.")
                                .size(11.0)
                                .color(COL_MUTED),
                        );
                        ui.horizontal(|ui| {
                            let e = ui.add(
                                egui::TextEdit::singleline(&mut self.custom_grub_efi_input)
                                    .desired_width((ui.available_width() - 180.0).max(220.0))
                                    .hint_text("e.g. C:\\WinLux\\boot\\winlux-grubx64.efi"),
                            );
                            if e.changed() {
                                self.rescan_iso();
                            }
                            #[cfg(windows)]
                            if ui.button("Browse .efi...").clicked() {
                                if let Some(file) = rfd::FileDialog::new()
                                    .add_filter("UEFI GRUB Loader", &["efi", "EFI"])
                                    .pick_file()
                                {
                                    self.custom_grub_efi_input = file.to_string_lossy().to_string();
                                    self.rescan_iso();
                                }
                            }
                        });
                    });
                }
                InstallSourceKind::Bundle => {
                    ui.label(
                        RichText::new("Select a folder containing rootfs.img.zst, winlux-manifest.json, and winlux-grubx64.efi.")
                            .size(11.5)
                            .color(COL_MUTED),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.bundle_dir_input)
                                .desired_width((ui.available_width() - 180.0).max(260.0))
                                .hint_text("e.g. C:\\Downloads\\cachyos-bundle"),
                        );
                        if edit.changed() {
                            self.artifacts = probe_bundle_dir(&PathBuf::from(self.bundle_dir_input.trim()));
                        }
                        if ui.button("Scan").clicked() {
                            self.artifacts = probe_bundle_dir(&PathBuf::from(self.bundle_dir_input.trim()));
                        }
                        #[cfg(windows)]
                        if ui.button("Browse Folder...").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.bundle_dir_input = dir.to_string_lossy().to_string();
                                self.artifacts = probe_bundle_dir(&dir);
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        status_badge(ui, "rootfs.img.zst", self.artifacts.rootfs_zst.is_some());
                        status_badge(ui, "winlux-manifest.json", self.artifacts.manifest_info.is_some());
                        status_badge(ui, "winlux-grubx64.efi", self.artifacts.grub_efi.is_some());
                        status_badge(ui, "Secure Boot payload", self.artifacts.has_secure_boot());
                    });
                }
            }
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if self.source_is_ready() {
                ui.label(RichText::new("✓ Source ready to configure").size(12.0).color(COL_SUCCESS));
            } else {
                let hint = match self.state.source_kind {
                    InstallSourceKind::Iso => "○ Select a .iso image above before installing (you can still preview Step 2).",
                    InstallSourceKind::Bundle => "○ Select a complete .img.zst bundle folder above before installing.",
                };
                ui.label(RichText::new(hint).size(12.0).color(COL_MUTED));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let next_btn = egui::Button::new(
                    RichText::new("Next: Storage & Options →").strong().color(Color32::WHITE),
                )
                .fill(COL_PRIMARY_BG)
                .stroke(Stroke::new(1.0_f32, COL_PRIMARY))
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(200.0, 34.0));
                if ui.add(next_btn).clicked() {
                    self.step = WizardStep::Configure;
                }
            });
        });
    }

    fn render_step_configure(&mut self, ui: &mut egui::Ui) {
        let entry = self.selected_entry().clone();

        if self.snapshot.secure_boot_enabled && !self.state.secure_boot {
            alert_banner(
                ui,
                COL_WARNING,
                COL_WARNING_BG,
                "Secure Boot is currently ON. Turn Secure Boot OFF in your UEFI/BIOS before booting stock .iso images or unsigned GRUB loaders.",
            );
            ui.add_space(8.0);
        }

        egui::ScrollArea::vertical().max_height(430.0).show(ui, |ui| {
            // Storage card
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!("Storage — {}", entry.name))
                        .size(14.5)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    let prev_mode = self.state.mode;
                    ui.radio_value(
                        &mut self.state.mode,
                        InstallMode::LoopNtfs,
                        "Loop Image on Any Drive (Keep Existing Data)",
                    );
                    ui.radio_value(
                        &mut self.state.mode,
                        InstallMode::DedicatedDrive,
                        "Dedicated Whole Drive (Erase Non-Windows Disk)",
                    );
                    if self.state.mode != prev_mode {
                        self.state.dedicated_wipe_ack = false;
                        self.state.dedicated_confirm_text.clear();
                    }
                });
                ui.add_space(6.0);

                if self.state.mode == InstallMode::DedicatedDrive {
                    // Auto-select first unlocked non-Windows disk if none selected
                    let first_unlocked = self
                        .snapshot
                        .disks
                        .iter()
                        .find(|d| !d.is_locked())
                        .map(|d| d.number);
                    if self.state.selected_disk_number.is_none() {
                        self.state.selected_disk_number = first_unlocked;
                    }
                    // Ensure selected disk isn't locked after a refresh
                    if let Some(sel) = self.state.selected_disk_number {
                        if self
                            .snapshot
                            .disks
                            .iter()
                            .any(|d| d.number == sel && d.is_locked())
                        {
                            self.state.selected_disk_number = first_unlocked;
                            self.state.dedicated_wipe_ack = false;
                            self.state.dedicated_confirm_text.clear();
                        }
                    }

                    if first_unlocked.is_none() {
                        alert_banner(
                            ui,
                            COL_WARNING,
                            COL_WARNING_BG,
                            "No unlocked non-Windows physical disk detected. Connect a secondary SSD/USB drive and click 'Re-scan System', or switch to Loop Image mode.",
                        );
                    } else {
                        let layout_desc = match self.state.source_kind {
                            InstallSourceKind::Iso => {
                                "GPT layout: 512 MiB FAT32 EFI (standalone bootable) + NTFS data partition holding the .iso. Windows metadata & Desktop shortcut stay on your OS drive."
                            }
                            InstallSourceKind::Bundle => {
                                "GPT layout: 512 MiB FAT32 EFI (standalone bootable) + raw Linux root partition. Windows metadata & Desktop shortcut stay on your OS drive."
                            }
                        };
                        ui.label(RichText::new(layout_desc).size(11.5).color(COL_MUTED));
                        ui.add_space(4.0);
                        for d in &self.snapshot.disks {
                            let enabled = !d.is_locked();
                            let selected = self.state.selected_disk_number == Some(d.number);
                            if ui
                                .add_enabled(enabled, egui::RadioButton::new(selected, d.display_name()))
                                .clicked()
                                && self.state.selected_disk_number != Some(d.number)
                            {
                                self.state.selected_disk_number = Some(d.number);
                                self.state.dedicated_wipe_ack = false;
                                self.state.dedicated_confirm_text.clear();
                            }
                        }

                        if let Some(sel_num) = self.state.selected_disk_number {
                            if let Some(disk) = self.snapshot.disks.iter().find(|d| d.number == sel_num) {
                                ui.add_space(8.0);
                                let phrase = self.state.expected_erase_phrase();
                                let confirmed = self.state.dedicated_confirmation_ok();
                                egui::Frame::new()
                                    .fill(if confirmed { COL_SUCCESS_BG } else { COL_DANGER_BG })
                                    .stroke(Stroke::new(
                                        1.2_f32,
                                        if confirmed { COL_SUCCESS } else { COL_DANGER },
                                    ))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("Destructive Wipe Confirmation")
                                                    .size(13.0)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            );
                                            if confirmed {
                                                pill_badge(ui, "✓ Confirmed", COL_SUCCESS, COL_SUCCESS_BG);
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.checkbox(
                                            &mut self.state.dedicated_wipe_ack,
                                            format!(
                                                "I understand Disk {} ({}, {:.1} GiB) will be completely erased and formatted as GPT.",
                                                disk.number, disk.friendly_name, disk.size_gib
                                            ),
                                        );
                                        ui.horizontal(|ui| {
                                            ui.label(format!("Type {} to confirm:", phrase));
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.state.dedicated_confirm_text)
                                                    .desired_width(170.0)
                                                    .hint_text(&phrase),
                                            );
                                        });
                                    });
                            }
                        }
                    }

                    if self.state.source_kind == InstallSourceKind::Iso {
                        ui.add_space(6.0);
                        egui::ComboBox::from_label("ISO Boot Preset")
                            .selected_text(self.state.iso_boot_preset.label())
                            .show_ui(ui, |ui| {
                                for p in IsoBootPreset::all() {
                                    ui.selectable_value(&mut self.state.iso_boot_preset, *p, p.label());
                                }
                            });
                        ui.label(
                            RichText::new(format!("Active preset: {}", self.effective_iso_preset().label()))
                                .size(11.0)
                                .color(COL_MUTED),
                        );
                    }
                } else {
                    // LoopNtfs mode: any Fixed or Removable volume without wiping it
                    let prev_drive = self.state.target_drive.clone();
                    egui::ComboBox::from_label("Target Drive (Internal or USB)")
                        .selected_text(format!("{}:\\", self.state.target_drive))
                        .show_ui(ui, |ui| {
                            for v in &self.snapshot.volumes {
                                if ui
                                    .selectable_value(&mut self.state.target_drive, v.letter.clone(), v.display_name())
                                    .clicked()
                                {
                                    self.state.host_uuid = v.uuid.clone();
                                }
                            }
                        });
                    if self.state.target_drive != prev_drive {
                        self.state.install_folder = format!("{}:\\WinLux\\{}", self.state.target_drive, self.state.distro_id);
                    }
                    if let Some(v) = self.snapshot.volumes.iter().find(|v| v.letter == self.state.target_drive) {
                        free_space_bar(ui, v);
                    }
                    ui.add_space(4.0);
                    match self.state.source_kind {
                        InstallSourceKind::Iso => {
                            ui.checkbox(
                                &mut self.state.iso_copy_to_install_dir,
                                "Copy .iso into the WinLux folder (recommended — keeps boot path intact even if you clean Downloads)",
                            );
                            ui.horizontal(|ui| {
                                ui.label("Install Folder:");
                                ui.add(egui::TextEdit::singleline(&mut self.state.install_folder).desired_width(340.0));
                            });
                            ui.add_space(4.0);
                            egui::ComboBox::from_label("ISO Boot Preset")
                                .selected_text(self.state.iso_boot_preset.label())
                                .show_ui(ui, |ui| {
                                    for p in IsoBootPreset::all() {
                                        ui.selectable_value(&mut self.state.iso_boot_preset, *p, p.label());
                                    }
                                });
                            ui.label(
                                RichText::new(format!("Active preset: {}", self.effective_iso_preset().label()))
                                    .size(11.0)
                                    .color(COL_MUTED),
                            );
                        }
                        InstallSourceKind::Bundle => {
                            ui.horizontal(|ui| {
                                ui.label("Install Folder:");
                                ui.add(egui::TextEdit::singleline(&mut self.state.install_folder).desired_width(340.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Disk Size (GiB):");
                                ui.add(egui::Slider::new(&mut self.state.size_gib, entry.min_gib.max(8)..=256));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Root Filesystem:");
                                ui.radio_value(&mut self.state.root_fs, "ext4".to_string(), "ext4 (best resize)");
                                ui.radio_value(&mut self.state.root_fs, "btrfs".to_string(), "btrfs (snapshots / zstd)");
                            });
                        }
                    }
                }
            });

            ui.add_space(10.0);

            // Options card
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                match self.state.source_kind {
                    InstallSourceKind::Iso => {
                        ui.label(RichText::new("Desktop Shortcut & Entry Details").size(14.5).strong().color(Color32::WHITE));
                        ui.add_space(6.0);
                        egui::Grid::new("iso_opts").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                            ui.label("Display Name:");
                            ui.add(egui::TextEdit::singleline(&mut self.state.distro_name).desired_width(240.0));
                            ui.end_row();
                            ui.label("Distro ID:");
                            ui.label(RichText::new(&self.state.distro_id).monospace().color(COL_PRIMARY));
                            ui.end_row();
                        });
                        ui.add_space(4.0);
                        ui.checkbox(
                            &mut self.state.add_desktop_icon,
                            "Add distro icon shortcut to Windows Desktop after setup",
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Note: Live ISOs boot into their own built-in live session and installer, so Linux username/password provisioning is skipped in ISO mode.")
                                .size(11.5)
                                .color(COL_MUTED),
                        );
                    }
                    InstallSourceKind::Bundle => {
                        ui.label(RichText::new("Linux Account & Desktop Integration").size(14.5).strong().color(Color32::WHITE));
                        ui.add_space(6.0);
                        egui::Grid::new("linux_opts").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                            ui.label("Username:");
                            ui.text_edit_singleline(&mut self.state.username);
                            ui.end_row();
                            ui.label("Hostname:");
                            ui.text_edit_singleline(&mut self.state.hostname);
                            ui.end_row();
                            ui.label("Timezone:");
                            ui.text_edit_singleline(&mut self.state.timezone);
                            ui.end_row();
                            ui.label("Keymap:");
                            ui.text_edit_singleline(&mut self.state.keymap);
                            ui.end_row();
                        });
                        ui.add_space(6.0);
                        ui.checkbox(&mut self.state.autologin, "Enable automatic console/TTY login");
                        ui.checkbox(
                            &mut self.state.add_desktop_icon,
                            "Add distro icon shortcut to Windows Desktop after installation",
                        );
                        let has_sb = self.artifacts.has_secure_boot();
                        if !has_sb {
                            self.state.secure_boot = false;
                        }
                        ui.add_enabled(
                            has_sb,
                            egui::Checkbox::new(
                                &mut self.state.secure_boot,
                                if has_sb {
                                    "Use Secure Boot shim + MOK payload"
                                } else {
                                    "Use Secure Boot shim + MOK payload (bundle lacks signed Secure Boot files)"
                                },
                            ),
                        );
                    }
                }
            });

            ui.add_space(10.0);

            // Post-Install Script card (Optional)
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Post-Install Script (Optional)")
                        .size(14.5)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.label(
                    RichText::new("Attach any supported script (.sh, .bash, .py, .pl, .zsh) for installing software, drivers, or tweaks. WinLux automatically converts Windows CRLF endings to Unix LF.")
                        .size(11.5)
                        .color(COL_MUTED),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.state.post_install_script_path)
                            .desired_width((ui.available_width() - 210.0).max(240.0))
                            .hint_text("e.g. C:\\Scripts\\my-setup.sh"),
                    );
                    #[cfg(windows)]
                    if ui.button("Browse Script...").clicked() {
                        if let Some(file) = rfd::FileDialog::new()
                            .add_filter("Supported Scripts", &["sh", "bash", "py", "pl", "zsh"])
                            .pick_file()
                        {
                            self.state.post_install_script_path = file.to_string_lossy().to_string();
                        }
                    }
                    if !self.state.post_install_script_path.is_empty() && ui.button("Clear").clicked() {
                        self.state.post_install_script_path.clear();
                    }
                });

                let sp = self.state.post_install_script_path.trim().to_string();
                if !sp.is_empty() {
                    let path_buf = PathBuf::from(&sp);
                    let exists = path_buf.is_file();
                    let interp = detect_script_interpreter(&sp);
                    let fname = path_buf
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| sp.clone());
                    let size_kib = std::fs::metadata(&path_buf)
                        .map(|m| m.len() as f64 / 1024.0)
                        .unwrap_or(0.0);

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if exists {
                            pill_badge(ui, &format!("✓ {fname} ({size_kib:.1} KiB)"), COL_SUCCESS, COL_SUCCESS_BG);
                        } else {
                            pill_badge(ui, "✕ File not found", COL_DANGER, COL_DANGER_BG);
                        }
                        if let Some(i) = interp {
                            pill_badge(ui, &format!("Interpreter: {i}"), COL_PRIMARY, COL_PRIMARY_BG);
                        } else {
                            pill_badge(ui, "✕ Unsupported extension", COL_DANGER, COL_DANGER_BG);
                        }
                        pill_badge(ui, "✓ Auto LF-normalized", COL_SUCCESS, COL_SUCCESS_BG);
                    });

                    ui.add_space(6.0);
                    match self.state.source_kind {
                        InstallSourceKind::Bundle => {
                            ui.checkbox(
                                &mut self.state.post_install_auto_run,
                                "Auto-run on first boot (also adds a Desktop shortcut to re-run anytime)",
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Run as:").size(12.0).color(COL_MUTED));
                                ui.radio_value(
                                    &mut self.state.post_install_run_as,
                                    PostInstallRunAs::User,
                                    "Normal User — opens terminal on first login (Recommended)",
                                );
                                ui.radio_value(
                                    &mut self.state.post_install_run_as,
                                    PostInstallRunAs::Root,
                                    "Root — unattended service after network-online",
                                );
                            });
                        }
                        InstallSourceKind::Iso => {
                            ui.label(
                                RichText::new("Note: Stock Live ISOs cannot auto-execute custom scripts before boot. WinLux stages this script (LF-normalized) in WinLux\\<id>\\post-install\\ so you can run it right after booting.")
                                    .size(11.5)
                                    .color(COL_MUTED),
                            );
                        }
                    }
                }
            });
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button("← Back").clicked() {
                self.step = WizardStep::SelectDistro;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let next_btn = egui::Button::new(
                    RichText::new("Next: Review & Install →").strong().color(Color32::WHITE),
                )
                .fill(COL_PRIMARY_BG)
                .stroke(Stroke::new(1.0_f32, COL_PRIMARY))
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(200.0, 34.0));
                if ui.add(next_btn).clicked() {
                    self.step = WizardStep::ReviewAndInstall;
                }
            });
        });
    }

    fn render_step_review(&mut self, ui: &mut egui::Ui) {
        let errs = self.state.validate();
        let source_ok = self.source_is_ready();
        let confirm_ok = self.state.dedicated_confirmation_ok();
        let script_trimmed = self.state.post_install_script_path.trim().to_string();
        let script_exists = script_trimmed.is_empty() || PathBuf::from(&script_trimmed).is_file();

        // 2-column summary table
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Installation Summary").size(15.0).strong().color(Color32::WHITE));
            ui.add_space(6.0);
            egui::Grid::new("review_summary")
                .num_columns(2)
                .spacing([20.0, 6.0])
                .show(ui, |ui| {
                    summary_row(ui, "Distro", &format!("{} ({})", self.state.distro_name, self.state.distro_id));
                    match self.state.source_kind {
                        InstallSourceKind::Iso => {
                            let src = if self.state.iso_source_path.trim().is_empty() {
                                "(not selected)".to_string()
                            } else {
                                format!("{} ({:.2} GiB)", self.state.iso_source_path.trim(), self.iso_info.size_gib())
                            };
                            summary_row(ui, "Source", &format!("ISO Image — {src}"));
                            summary_row(ui, "Boot Preset", self.effective_iso_preset().label());
                            if self.state.mode == InstallMode::LoopNtfs {
                                summary_row(
                                    ui,
                                    "ISO Storage",
                                    if self.state.iso_copy_to_install_dir {
                                        "Copy into WinLux folder"
                                    } else {
                                        "Boot in-place from current path"
                                    },
                                );
                            }
                        }
                        InstallSourceKind::Bundle => {
                            summary_row(ui, "Source", &format!("WinLux Bundle — {}", self.bundle_dir_input.trim()));
                            summary_row(ui, "Size / FS", &format!("{} GiB ({})", self.state.size_gib, self.state.root_fs));
                            summary_row(ui, "Account", &format!("{} @ {}", self.state.username, self.state.hostname));
                        }
                    }
                    summary_row(ui, "Install Mode", self.state.mode.label());
                    if self.state.mode == InstallMode::DedicatedDrive {
                        let disk_desc = self
                            .state
                            .selected_disk_number
                            .and_then(|n| self.snapshot.disks.iter().find(|d| d.number == n))
                            .map(|d| d.display_name())
                            .unwrap_or_else(|| "(none selected)".to_string());
                        summary_row(ui, "Target Disk", &disk_desc);
                    }
                    summary_row(ui, "Metadata Dir", &self.state.install_folder);
                    summary_row(ui, "EFI Directory", &format!("\\EFI\\{}", self.state.efi_dir_name()));
                    summary_row(
                        ui,
                        "Desktop Shortcut",
                        if self.state.add_desktop_icon {
                            "Yes (Windows Desktop .lnk)"
                        } else {
                            "No"
                        },
                    );
                    let pi_summary = if script_trimmed.is_empty() {
                        "None".to_string()
                    } else {
                        let fname = PathBuf::from(&script_trimmed)
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| script_trimmed.clone());
                        let interp = detect_script_interpreter(&script_trimmed).unwrap_or("unsupported");
                        match self.state.source_kind {
                            InstallSourceKind::Bundle => {
                                let mode = if self.state.post_install_auto_run {
                                    "auto-run"
                                } else {
                                    "manual"
                                };
                                format!(
                                    "{fname} ({interp}, {}, {mode})",
                                    self.state.post_install_run_as.label()
                                )
                            }
                            InstallSourceKind::Iso => {
                                format!("{fname} ({interp}, staged in post-install\\)")
                            }
                        }
                    };
                    summary_row(ui, "Post-Install Script", &pi_summary);
                });
        });

        ui.add_space(10.0);

        // Pre-flight Checklist
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Pre-flight Checklist").size(14.0).strong().color(Color32::WHITE));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if source_ok {
                    checklist_line(ui, COL_SUCCESS, "✓", "Installation source verified and ready.");
                } else {
                    checklist_line(ui, COL_DANGER, "✕", "Installation source is missing or incomplete.");
                    if ui.small_button("← Go to Step 1").clicked() {
                        self.step = WizardStep::SelectDistro;
                    }
                }
            });
            if errs.is_empty() {
                checklist_line(ui, COL_SUCCESS, "✓", "Configuration validated cleanly.");
            } else {
                for e in &errs {
                    checklist_line(ui, COL_DANGER, "✕", e);
                }
            }
            if self.state.mode == InstallMode::DedicatedDrive {
                ui.horizontal(|ui| {
                    if confirm_ok {
                        checklist_line(
                            ui,
                            COL_SUCCESS,
                            "✓",
                            &format!(
                                "Destructive wipe confirmed for Disk {}.",
                                self.state.selected_disk_number.unwrap_or(0)
                            ),
                        );
                    } else {
                        checklist_line(
                            ui,
                            COL_DANGER,
                            "✕",
                            "Complete the destructive wipe confirmation in Step 2 before installing.",
                        );
                        if ui.small_button("← Go to Step 2").clicked() {
                            self.step = WizardStep::Configure;
                        }
                    }
                });
            }
            if !script_exists {
                checklist_line(
                    ui,
                    COL_DANGER,
                    "✕",
                    "Post-install script file not found. Update or clear it in Step 2.",
                );
            } else if !script_trimmed.is_empty() && detect_script_interpreter(&script_trimmed).is_some() {
                checklist_line(
                    ui,
                    COL_SUCCESS,
                    "✓",
                    "Post-install script ready (will be normalized to Unix LF).",
                );
            }
            if self.snapshot.fast_startup_enabled == Some(true) {
                checklist_line(
                    ui,
                    COL_WARNING,
                    "⚠",
                    "Windows Fast Startup is ON. Disable it in Settings & Tools before writing to NTFS from Linux.",
                );
            }
            if self.snapshot.secure_boot_enabled && !self.state.secure_boot {
                checklist_line(
                    ui,
                    COL_WARNING,
                    "⚠",
                    "Secure Boot is ON. Turn it OFF in UEFI/BIOS before booting stock ISOs or unsigned GRUB.",
                );
            }
            checklist_line(
                ui,
                COL_SUCCESS,
                "✓",
                "Windows stays your default OS (registered with displayorder /addlast).",
            );
        });

        ui.add_space(10.0);

        // Action bar
        let can_install =
            !self.installing && errs.is_empty() && source_ok && confirm_ok && script_exists;
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.installing, egui::Button::new("← Back")).clicked() {
                self.step = WizardStep::Configure;
            }
            if ui.button("Export Dry-Run JSON").clicked() {
                match serde_json::to_string_pretty(&self.state.to_install_config()) {
                    Ok(json) => {
                        let out = PathBuf::from(format!("winlux-{}-dryrun.json", self.state.distro_id));
                        match std::fs::write(&out, json) {
                            Ok(()) => self.set_toast(ToastKind::Success, format!("Exported {}", out.display())),
                            Err(e) => self.set_toast(ToastKind::Error, format!("Export failed: {e}")),
                        }
                    }
                    Err(e) => self.set_toast(ToastKind::Error, format!("Serialize failed: {e}")),
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let install_lbl = format!("Install {}", self.state.distro_name);
                let btn = egui::Button::new(RichText::new(install_lbl).strong().color(Color32::WHITE))
                    .fill(if can_install { COL_SUCCESS_BG } else { COL_ELEVATED })
                    .stroke(Stroke::new(1.0_f32, if can_install { COL_SUCCESS } else { COL_BORDER }))
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(170.0, 36.0));
                if ui.add_enabled(can_install, btn).clicked() {
                    let (tx, rx) = mpsc::channel();
                    self.deploy_rx = Some(rx);
                    self.installing = true;
                    self.install_succeeded = false;
                    self.progress = 0.0;
                    self.progress_label = "Starting installation...".to_string();
                    self.logs.clear();
                    let st = self.state.clone();
                    let entry = self.selected_entry().clone();
                    match st.source_kind {
                        InstallSourceKind::Iso => {
                            let info = self.iso_info.clone();
                            std::thread::spawn(move || deploy_iso_distro(st, entry, info, tx));
                        }
                        InstallSourceKind::Bundle => {
                            let arts = self.artifacts.clone();
                            std::thread::spawn(move || deploy_distro(st, entry, arts, tx));
                        }
                    }
                }
            });
        });

        if self.installing || !self.logs.is_empty() {
            ui.add_space(10.0);
            ui.add(
                egui::ProgressBar::new(self.progress)
                    .text(&self.progress_label)
                    .fill(COL_PRIMARY),
            );
            ui.add_space(6.0);
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .max_height(125.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.logs {
                            ui.label(RichText::new(line).monospace().size(11.0).color(COL_TEXT));
                        }
                    });
            });
            if self.install_succeeded && !self.installing {
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Go to Installed Distros →").strong().color(Color32::WHITE))
                                .fill(COL_PRIMARY_BG)
                                .stroke(Stroke::new(1.0_f32, COL_PRIMARY)),
                        )
                        .clicked()
                    {
                        self.tab = NavTab::Dashboard;
                    }
                });
            }
        }
    }

    fn render_settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new("Settings & Tools").size(22.0).strong().color(Color32::WHITE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Re-scan System").clicked() {
                    self.refresh_system();
                }
            });
        });
        ui.add_space(10.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            // Firmware & System Health
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("System Health & Firmware").size(14.5).strong().color(Color32::WHITE));
                ui.add_space(6.0);
                egui::Grid::new("sys_health_grid").num_columns(2).spacing([20.0, 6.0]).show(ui, |ui| {
                    summary_row(
                        ui,
                        "Environment",
                        if self.snapshot.is_windows { "Windows (Live Mode)" } else { "Linux (UI Preview Mode)" },
                    );
                    summary_row(
                        ui,
                        "Boot Firmware",
                        if self.snapshot.uefi_mode { "UEFI" } else { "Legacy BIOS / Unknown" },
                    );
                    summary_row(
                        ui,
                        "Secure Boot",
                        if self.snapshot.secure_boot_enabled {
                            "Enabled (turn OFF for stock ISOs / unsigned GRUB)"
                        } else {
                            "Disabled (recommended)"
                        },
                    );
                    let fs_str = match self.snapshot.fast_startup_enabled {
                        Some(true) => "Enabled (disable before mounting NTFS rw from Linux)",
                        Some(false) => "Disabled (safe)",
                        None => "Unknown",
                    };
                    summary_row(ui, "Windows Fast Startup", fs_str);
                });
                if self.snapshot.is_windows && self.snapshot.fast_startup_enabled == Some(true) {
                    ui.add_space(8.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Disable Fast Startup (powercfg /h off)").strong().color(Color32::WHITE))
                                .fill(COL_WARNING_BG)
                                .stroke(Stroke::new(1.0_f32, COL_WARNING)),
                        )
                        .clicked()
                    {
                        match disable_fast_startup() {
                            Ok(msg) => {
                                self.set_toast(ToastKind::Success, msg);
                                self.snapshot = probe_system();
                            }
                            Err(e) => self.set_toast(ToastKind::Error, format!("{e:#}")),
                        }
                    }
                }
            });

            ui.add_space(10.0);

            // Detected Volumes & Physical Disks
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Detected Volumes").size(14.5).strong().color(Color32::WHITE));
                ui.add_space(6.0);
                for v in &self.snapshot.volumes {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(v.display_name()).strong().color(COL_TEXT));
                        if v.is_system {
                            pill_badge(ui, "OS", COL_PRIMARY, COL_PRIMARY_BG);
                        }
                        let uuid_str = v.uuid.as_deref().unwrap_or("UUID unavailable");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("UUID: {uuid_str}")).monospace().size(11.0).color(COL_MUTED));
                        });
                    });
                    free_space_bar(ui, v);
                    ui.add_space(6.0);
                }

                ui.separator();
                ui.add_space(6.0);
                ui.label(RichText::new("Physical Disks").size(14.5).strong().color(Color32::WHITE));
                ui.add_space(4.0);
                for d in &self.snapshot.disks {
                    ui.label(RichText::new(format!("• {}", d.display_name())).color(COL_TEXT).size(12.5));
                }
            });

            ui.add_space(10.0);

            // Distro Builder & ISO Guide
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("ISO Images & Persistent Bundles Guide").size(14.5).strong().color(Color32::WHITE));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("• ISO Image (.iso): Download any official Linux ISO and select it in Install Distro → Step 1. WinLux generates a UEFI GRUB loopback entry and registers a one-shot reboot icon on your Desktop.")
                        .size(12.0)
                        .color(COL_TEXT),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("• Persistent WinLux Bundle (.img.zst): Build a full persistent loop image on Linux with:")
                        .size(12.0)
                        .color(COL_TEXT),
                );
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(COL_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, COL_BORDER))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("sudo ./distro-builder/arch-cachyos/build-distro.sh --distro cachyos --desktop kde --size-gib 14")
                                .monospace()
                                .size(11.5)
                                .color(COL_PRIMARY),
                        );
                    });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Safety reminder: Disable Windows Fast Startup, turn Secure Boot OFF for stock ISOs/unsigned GRUB, and keep BitLocker disabled/decrypted on the drive hosting loop images.")
                        .size(11.5)
                        .color(COL_MUTED),
                );
            });
        });
    }
}

impl eframe::App for WinLuxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_deploy();
        if self.installing {
            ctx.request_repaint();
        }

        egui::SidePanel::left("winlux_nav")
            .resizable(false)
            .exact_width(214.0)
            .frame(egui::Frame::new().fill(COL_SIDEBAR).inner_margin(Margin::same(12)))
            .show(ctx, |ui| self.render_sidebar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(COL_CANVAS).inner_margin(Margin::same(22)))
            .show(ctx, |ui| {
                if let Some((kind, text)) = self.toast.as_ref().map(|t| (t.kind, t.text.clone())) {
                    let (fg, bg) = match kind {
                        ToastKind::Info => (COL_PRIMARY, COL_PRIMARY_BG),
                        ToastKind::Success => (COL_SUCCESS, COL_SUCCESS_BG),
                        ToastKind::Warning => (COL_WARNING, COL_WARNING_BG),
                        ToastKind::Error => (COL_DANGER, COL_DANGER_BG),
                    };
                    egui::Frame::new()
                        .fill(bg)
                        .stroke(Stroke::new(1.0_f32, fg))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(text).color(Color32::WHITE).size(12.5));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("Dismiss").clicked() {
                                        self.toast = None;
                                    }
                                });
                            });
                        });
                    ui.add_space(10.0);
                }

                match self.tab {
                    NavTab::Dashboard => self.render_dashboard(ui),
                    NavTab::Install => self.render_install_wizard(ui),
                    NavTab::Settings => self.render_settings(ui),
                }
            });
    }
}

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(COL_CARD)
        .stroke(Stroke::new(1.0_f32, COL_BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}

fn pill_badge(ui: &mut egui::Ui, label: &str, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(10.0).strong().color(fg));
        });
}

fn health_row(ui: &mut egui::Ui, label: &str, val: &str, val_col: Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.0).color(COL_MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(val).size(11.0).strong().color(val_col));
        });
    });
}

fn how_it_works_step(ui: &mut egui::Ui, num: &str, title: &str, desc: &str) {
    egui::Frame::new()
        .fill(COL_ELEVATED)
        .stroke(Stroke::new(1.0_f32, COL_BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_height(92.0);
            ui.horizontal(|ui| {
                pill_badge(ui, num, COL_PRIMARY, COL_PRIMARY_BG);
                ui.label(RichText::new(title).size(13.0).strong().color(Color32::WHITE));
            });
            ui.add_space(4.0);
            ui.label(RichText::new(desc).size(11.5).color(COL_MUTED));
        });
}

fn status_badge(ui: &mut egui::Ui, label: &str, ok: bool) {
    let (fg, bg, mark) = if ok {
        (COL_SUCCESS, COL_SUCCESS_BG, "✓")
    } else {
        (COL_MUTED, COL_ELEVATED, "○")
    };
    pill_badge(ui, &format!("{mark} {label}"), fg, bg);
}

fn alert_banner(ui: &mut egui::Ui, fg: Color32, bg: Color32, text: &str) {
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(format!("⚠ {text}")).size(12.0).color(Color32::WHITE));
        });
}

fn summary_row(ui: &mut egui::Ui, key: &str, val: &str) {
    ui.label(RichText::new(key).size(12.0).color(COL_MUTED));
    ui.label(RichText::new(val).size(12.0).strong().color(COL_TEXT));
    ui.end_row();
}

fn checklist_line(ui: &mut egui::Ui, col: Color32, mark: &str, text: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(mark).size(12.5).strong().color(col));
        ui.label(RichText::new(text).size(12.0).color(COL_TEXT));
    });
}

fn free_space_bar(ui: &mut egui::Ui, v: &sysprobe::VolumeInfo) {
    let used = v.used_fraction();
    let col = if used > 0.90 {
        COL_DANGER
    } else if used > 0.75 {
        COL_WARNING
    } else {
        COL_PRIMARY
    };
    ui.add(
        egui::ProgressBar::new(used)
            .desired_height(14.0)
            .fill(col)
            .text(
                RichText::new(format!("{:.1} GiB free of {:.1} GiB", v.free_gib, v.total_gib))
                    .size(10.5)
                    .color(Color32::WHITE),
            ),
    );
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = COL_CANVAS;
    visuals.panel_fill = COL_CANVAS;
    visuals.override_text_color = Some(COL_TEXT);
    visuals.widgets.noninteractive.bg_fill = COL_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, COL_BORDER);
    visuals.widgets.inactive.bg_fill = COL_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, COL_BORDER);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(52, 62, 80);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, COL_PRIMARY);
    visuals.widgets.active.bg_fill = COL_PRIMARY_BG;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, COL_PRIMARY);
    visuals.selection.bg_fill = COL_PRIMARY_BG;
    visuals.selection.stroke = Stroke::new(1.0_f32, COL_PRIMARY);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    ctx.set_style(style);
}

fn load_png_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<TextureHandle> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let slice = &buf[..info.buffer_size()];
    let img = ColorImage::from_rgba_unmultiplied([info.width as usize, info.height as usize], slice);
    Some(ctx.load_texture(name, img, egui::TextureOptions::LINEAR))
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 660.0])
            .with_min_inner_size([820.0, 560.0])
            .with_title("WinLux — Linux on Windows Launcher"),
        ..Default::default()
    };
    eframe::run_native(
        "WinLux",
        options,
        Box::new(|cc| Ok(Box::new(WinLuxApp::new(cc)))),
    )
}
