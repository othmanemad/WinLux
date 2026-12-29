mod catalog;
mod deploy;
mod model;
mod sysprobe;

use catalog::{load_catalog, winlux_logo_png_bytes, DistroEntry};
use deploy::{deploy_distro, launch_distro, repair_desktop_shortcut, uninstall_distro, DeployEvent};
use eframe::egui::{self, Color32, ColorImage, CornerRadius, RichText, Stroke, TextureHandle, Vec2};
use model::{InstallMode, WinLuxState};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use sysprobe::{probe_bundle_dir, probe_system, BundleArtifacts, SystemSnapshot};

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

struct WinLuxApp {
    tab: NavTab,
    step: WizardStep,
    catalog: Vec<DistroEntry>,
    selected_idx: usize,
    search: String,
    bundle_dir_input: String,
    artifacts: BundleArtifacts,
    state: WinLuxState,
    snapshot: SystemSnapshot,
    icons: HashMap<String, TextureHandle>,
    logo_tex: Option<TextureHandle>,
    deploy_rx: Option<Receiver<DeployEvent>>,
    installing: bool,
    progress: f32,
    progress_label: String,
    logs: Vec<String>,
    toast: Option<String>,
}

impl WinLuxApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_theme(&cc.egui_ctx);
        let catalog = load_catalog();
        let snapshot = probe_system();
        let first = catalog.first().cloned().unwrap_or(DistroEntry {
            id: "custom".to_string(),
            name: "Custom Linux".to_string(),
            tagline: "Custom loop image".to_string(),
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
        if let Some(vol) = snapshot.volumes.iter().find(|v| v.is_system).or_else(|| snapshot.volumes.first()) {
            state.target_drive = vol.letter.clone();
            state.host_uuid = vol.uuid.clone();
            state.install_folder = format!("{}:\\WinLux\\{}", vol.letter, state.distro_id);
        }

        let mut icons = HashMap::new();
        for entry in &catalog {
            if let Some(tex) = load_png_texture(&cc.egui_ctx, &format!("icon_{}", entry.id), entry.icon_png_bytes()) {
                icons.insert(entry.id.clone(), tex);
            }
        }
        let logo_tex = load_png_texture(&cc.egui_ctx, "winlux_logo", winlux_logo_png_bytes());

        Self {
            tab: NavTab::Dashboard,
            step: WizardStep::SelectDistro,
            catalog,
            selected_idx: 0,
            search: String::new(),
            bundle_dir_input: String::new(),
            artifacts: BundleArtifacts::default(),
            state,
            snapshot,
            icons,
            logo_tex,
            deploy_rx: None,
            installing: false,
            progress: 0.0,
            progress_label: String::new(),
            logs: Vec::new(),
            toast: None,
        }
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

    fn poll_deploy(&mut self) {
        let mut finished = false;
        if let Some(rx) = &self.deploy_rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    DeployEvent::Progress { frac, label } => {
                        self.progress = frac;
                        self.progress_label = label;
                    }
                    DeployEvent::Log(line) => self.logs.push(line),
                    DeployEvent::Finished(meta) => {
                        self.toast = Some(format!("Installed {}! Desktop icon ready.", meta.distro_name));
                        self.snapshot.installed.push(meta);
                        self.installing = false;
                        finished = true;
                    }
                    DeployEvent::Failed(msg) => {
                        self.toast = Some(format!("Install failed: {msg}"));
                        self.installing = false;
                        finished = true;
                    }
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
                ui.add(egui::Image::new(logo).fit_to_exact_size(Vec2::splat(34.0)));
            }
            ui.vertical(|ui| {
                ui.label(RichText::new("WinLux").size(19.0).strong().color(Color32::WHITE));
                ui.label(RichText::new("Linux on Windows").size(11.0).color(Color32::from_rgb(148, 163, 184)));
            });
        });
        ui.add_space(14.0);
        ui.separator();
        ui.add_space(8.0);

        for (tab, label) in [
            (NavTab::Dashboard, "Installed Distros"),
            (NavTab::Install, "Install Distro"),
            (NavTab::Settings, "Settings & Tools"),
        ] {
            let active = self.tab == tab;
            let btn = egui::Button::new(
                RichText::new(label)
                    .size(13.5)
                    .color(if active { Color32::WHITE } else { Color32::from_rgb(190, 200, 212) }),
            )
            .fill(if active {
                Color32::from_rgb(29, 78, 104)
            } else {
                Color32::TRANSPARENT
            })
            .stroke(if active {
                Stroke::new(1.0_f32, Color32::from_rgb(61, 174, 233))
            } else {
                Stroke::NONE
            })
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(ui.available_width(), 34.0));
            if ui.add(btn).clicked() {
                self.tab = tab;
            }
            ui.add_space(4.0);
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(6.0);
            let mode_str = if self.snapshot.is_windows { "Windows Live" } else { "Linux Preview" };
            ui.label(RichText::new(format!("Mode: {mode_str}")).size(11.0).color(Color32::from_rgb(120, 134, 148)));
            let sb_str = if self.snapshot.secure_boot_enabled { "Secure Boot: ON" } else { "Secure Boot: OFF" };
            ui.label(RichText::new(sb_str).size(11.0).color(Color32::from_rgb(120, 134, 148)));
            ui.separator();
        });
    }

    fn render_dashboard(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new("Installed Linux Distros").size(22.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(RichText::new("+ Install New Distro").strong()).clicked() {
                    self.tab = NavTab::Install;
                    self.step = WizardStep::SelectDistro;
                }
            });
        });
        ui.label(
            RichText::new("Launch any installed distro directly — Windows stays your default OS.")
                .color(Color32::from_rgb(160, 172, 184)),
        );
        ui.add_space(12.0);

        if self.snapshot.installed.is_empty() {
            card_frame().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    ui.label(RichText::new("No Linux distros installed yet").size(17.0).strong());
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Pick a distro from the catalog or import a .img.zst bundle.\nEach installed distro gets its own icon on your Windows Desktop.")
                            .color(Color32::from_rgb(160, 172, 184)),
                    );
                    ui.add_space(16.0);
                    if ui.add(
                        egui::Button::new(RichText::new("Browse Distro Catalog").size(14.0).strong())
                            .fill(Color32::from_rgb(29, 78, 104))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(61, 174, 233)))
                            .min_size(Vec2::new(200.0, 38.0)),
                    ).clicked() {
                        self.tab = NavTab::Install;
                        self.step = WizardStep::SelectDistro;
                    }
                    ui.add_space(28.0);
                });
            });
            return;
        }

        let installed = self.snapshot.installed.clone();
        let mut to_remove: Option<usize> = None;
        for (i, info) in installed.iter().enumerate() {
            card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tex) = self.icons.get(&info.distro_id).or_else(|| self.icons.get("custom")) {
                        ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(44.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&info.distro_name).size(16.0).strong());
                        ui.label(
                            RichText::new(format!(
                                "{}  •  {} GiB ({})  •  {}",
                                info.install_dir, info.size_gib, info.root_fs, info.efi_dir
                            ))
                            .size(11.5)
                            .color(Color32::from_rgb(160, 172, 184)),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Uninstall").clicked() {
                            match uninstall_distro(info) {
                                Ok(msg) => {
                                    self.toast = Some(msg);
                                    if self.snapshot.is_windows {
                                        to_remove = Some(i);
                                    }
                                }
                                Err(e) => self.toast = Some(format!("Uninstall error: {e:#}")),
                            }
                        }
                        if ui.button("Desktop Icon").clicked() {
                            match repair_desktop_shortcut(info) {
                                Ok(msg) => self.toast = Some(msg),
                                Err(e) => self.toast = Some(format!("Shortcut error: {e:#}")),
                            }
                        }
                        let launch_btn = egui::Button::new(RichText::new("Launch").strong().color(Color32::WHITE))
                            .fill(Color32::from_rgb(30, 100, 62))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(39, 174, 96)));
                        if ui.add(launch_btn).clicked() {
                            match launch_distro(info) {
                                Ok(msg) => self.toast = Some(msg),
                                Err(e) => self.toast = Some(format!("Launch error: {e:#}")),
                            }
                        }
                    });
                });
            });
            ui.add_space(8.0);
        }
        if let Some(idx) = to_remove {
            self.snapshot.installed.remove(idx);
        }
    }

    fn render_install_wizard(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new("Install a Linux Distro").size(22.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (st, name) in [
                    (WizardStep::ReviewAndInstall, "3. Review"),
                    (WizardStep::Configure, "2. Configure"),
                    (WizardStep::SelectDistro, "1. Distro"),
                ] {
                    let active = self.step == st;
                    let col = if active { Color32::from_rgb(61, 174, 233) } else { Color32::from_rgb(130, 142, 154) };
                    if ui.selectable_label(active, RichText::new(name).color(col).strong()).clicked() && !self.installing {
                        self.step = st;
                    }
                }
            });
        });
        ui.separator();
        ui.add_space(8.0);

        match self.step {
            WizardStep::SelectDistro => self.render_step_select(ui),
            WizardStep::Configure => self.render_step_configure(ui),
            WizardStep::ReviewAndInstall => self.render_step_review(ui),
        }
    }

    fn render_step_select(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Search:");
            ui.text_edit_singleline(&mut self.search);
        });
        ui.add_space(8.0);

        let q = self.search.to_ascii_lowercase();
        let matches: Vec<usize> = self
            .catalog
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                q.is_empty()
                    || e.name.to_ascii_lowercase().contains(&q)
                    || e.family.to_ascii_lowercase().contains(&q)
                    || e.tagline.to_ascii_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect();

        let mut pick: Option<usize> = None;
        egui::ScrollArea::vertical().max_height(315.0).show(ui, |ui| {
            egui::Grid::new("distro_grid")
                .num_columns(2)
                .spacing([10.0, 10.0])
                .show(ui, |ui| {
                    for (pos, &idx) in matches.iter().enumerate() {
                        let e = &self.catalog[idx];
                        let selected = idx == self.selected_idx;
                        let accent = Color32::from_rgb(e.accent_rgb[0], e.accent_rgb[1], e.accent_rgb[2]);
                        let frame = egui::Frame::new()
                            .fill(if selected { Color32::from_rgb(38, 49, 58) } else { Color32::from_rgb(43, 47, 52) })
                            .stroke(Stroke::new(if selected { 1.8_f32 } else { 1.0_f32 }, if selected { accent } else { Color32::from_rgb(68, 73, 79) }))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(10.0);
                        let resp = frame.show(ui, |ui| {
                            ui.set_min_size(Vec2::new(280.0, 74.0));
                            ui.horizontal(|ui| {
                                if let Some(tex) = self.icons.get(&e.id) {
                                    ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(42.0)));
                                }
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&e.name).size(14.5).strong());
                                        ui.label(RichText::new(&e.desktop).size(10.5).color(accent));
                                    });
                                    ui.label(RichText::new(&e.tagline).size(11.0).color(Color32::from_rgb(175, 185, 195)));
                                    ui.label(RichText::new(format!("Rec: {} GiB • Family: {}", e.recommended_gib, e.family)).size(10.0).color(Color32::from_rgb(130, 142, 154)));
                                });
                            });
                        }).response;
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
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Local Distro Bundle Folder (.img.zst + winlux-manifest.json + winlux-grubx64.efi)").strong());
            ui.horizontal(|ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut self.bundle_dir_input).desired_width(420.0).hint_text("e.g. C:\\Downloads\\cachyos-bundle"));
                if edit.changed() {
                    self.artifacts = probe_bundle_dir(&PathBuf::from(self.bundle_dir_input.trim()));
                }
                if ui.button("Scan").clicked() {
                    self.artifacts = probe_bundle_dir(&PathBuf::from(self.bundle_dir_input.trim()));
                }
                #[cfg(windows)]
                if ui.button("Browse...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.bundle_dir_input = dir.to_string_lossy().to_string();
                        self.artifacts = probe_bundle_dir(&dir);
                    }
                }
            });
            ui.horizontal(|ui| {
                status_badge(ui, "rootfs.img.zst", self.artifacts.rootfs_zst.is_some());
                status_badge(ui, "manifest.json", self.artifacts.manifest_info.is_some());
                status_badge(ui, "grubx64.efi", self.artifacts.grub_efi.is_some());
                status_badge(ui, "Secure Boot", self.artifacts.has_secure_boot());
            });
        });

        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            if ui.button(RichText::new("Next: Configure →").strong()).clicked() {
                self.step = WizardStep::Configure;
            }
        });
    }

    fn render_step_configure(&mut self, ui: &mut egui::Ui) {
        let entry = self.selected_entry().clone();
        card_frame().show(ui, |ui| {
            ui.label(RichText::new(format!("Storage — {}", entry.name)).strong());
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.state.mode, InstallMode::LoopNtfs, InstallMode::LoopNtfs.label());
                ui.radio_value(&mut self.state.mode, InstallMode::DedicatedDrive, InstallMode::DedicatedDrive.label());
            });
            ui.add_space(6.0);

            if self.state.mode == InstallMode::LoopNtfs {
                let prev_drive = self.state.target_drive.clone();
                egui::ComboBox::from_label("Target Windows Drive")
                    .selected_text(format!("{}:\\", self.state.target_drive))
                    .show_ui(ui, |ui| {
                        for v in &self.snapshot.volumes {
                            if ui.selectable_value(&mut self.state.target_drive, v.letter.clone(), v.display_name()).clicked() {
                                self.state.host_uuid = v.uuid.clone();
                            }
                        }
                    });
                if self.state.target_drive != prev_drive {
                    self.state.install_folder = format!("{}:\\WinLux\\{}", self.state.target_drive, self.state.distro_id);
                }
                ui.horizontal(|ui| {
                    ui.label("Install Folder:");
                    ui.text_edit_singleline(&mut self.state.install_folder);
                });
            }
            ui.horizontal(|ui| {
                ui.label("Disk Size (GiB):");
                ui.add(egui::Slider::new(&mut self.state.size_gib, entry.min_gib.max(8)..=256));
            });
            ui.horizontal(|ui| {
                ui.label("Root Filesystem:");
                ui.radio_value(&mut self.state.root_fs, "ext4".to_string(), "ext4 (best resize)");
                ui.radio_value(&mut self.state.root_fs, "btrfs".to_string(), "btrfs (snapshots/zstd)");
            });
        });

        ui.add_space(8.0);
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Linux Account & Desktop Integration").strong());
            egui::Grid::new("linux_opts").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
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
            ui.checkbox(&mut self.state.autologin, "Enable automatic console/TTY login");
            ui.checkbox(&mut self.state.add_desktop_icon, "Add distro icon shortcut to Windows Desktop after installation");
            ui.checkbox(&mut self.state.secure_boot, "Use Secure Boot shim + MOK payload (requires full SB bundle)");
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("← Back").clicked() {
                self.step = WizardStep::SelectDistro;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(RichText::new("Next: Review & Install →").strong()).clicked() {
                    self.step = WizardStep::ReviewAndInstall;
                }
            });
        });
    }

    fn render_step_review(&mut self, ui: &mut egui::Ui) {
        let errs = self.state.validate();
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Installation Summary").size(15.0).strong());
            ui.label(format!("Distro: {} ({})", self.state.distro_name, self.state.distro_id));
            ui.label(format!("Mode: {}", self.state.mode.label()));
            ui.label(format!("Location: {} ({} GiB {})", self.state.install_folder, self.state.size_gib, self.state.root_fs));
            ui.label(format!("User / Host: {} @ {}", self.state.username, self.state.hostname));
            ui.label(format!("Desktop Icon: {}", if self.state.add_desktop_icon { "Yes (Windows Desktop .lnk)" } else { "No" }));
            ui.label(format!("Bundle Ready: {}", if self.artifacts.is_ready() { "Yes" } else { "No — select a bundle in Step 1" }));
        });

        if !errs.is_empty() {
            ui.add_space(6.0);
            for e in &errs {
                ui.colored_label(Color32::from_rgb(239, 83, 80), format!("• {e}"));
            }
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.installing, egui::Button::new("← Back")).clicked() {
                self.step = WizardStep::Configure;
            }
            if ui.button("Export Dry-Run JSON").clicked() {
                match serde_json::to_string_pretty(&self.state.to_install_config()) {
                    Ok(json) => {
                        let out = PathBuf::from(format!("winlux-{}-dryrun.json", self.state.distro_id));
                        match std::fs::write(&out, json) {
                            Ok(()) => self.toast = Some(format!("Exported {}", out.display())),
                            Err(e) => self.toast = Some(format!("Export failed: {e}")),
                        }
                    }
                    Err(e) => self.toast = Some(format!("Serialize failed: {e}")),
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_install = !self.installing && errs.is_empty() && self.artifacts.is_ready();
                let btn = egui::Button::new(RichText::new("Install Now").strong().color(Color32::WHITE))
                    .fill(if can_install { Color32::from_rgb(30, 100, 62) } else { Color32::from_rgb(60, 65, 70) })
                    .min_size(Vec2::new(130.0, 32.0));
                if ui.add_enabled(can_install, btn).clicked() {
                    let (tx, rx) = mpsc::channel();
                    self.deploy_rx = Some(rx);
                    self.installing = true;
                    self.progress = 0.0;
                    self.progress_label = "Starting...".to_string();
                    self.logs.clear();
                    let st = self.state.clone();
                    let entry = self.selected_entry().clone();
                    let arts = self.artifacts.clone();
                    std::thread::spawn(move || deploy_distro(st, entry, arts, tx));
                }
            });
        });

        if self.installing || !self.logs.is_empty() {
            ui.add_space(10.0);
            ui.add(egui::ProgressBar::new(self.progress).text(&self.progress_label));
            card_frame().show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(140.0).stick_to_bottom(true).show(ui, |ui| {
                    for line in &self.logs {
                        ui.label(RichText::new(line).monospace().size(11.0));
                    }
                });
            });
        }
    }

    fn render_settings(&self, ui: &mut egui::Ui) {
        ui.heading(RichText::new("Settings & Tools").size(22.0).strong());
        ui.add_space(10.0);
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("System Probe").strong());
            ui.label(format!("OS Environment: {}", if self.snapshot.is_windows { "Windows" } else { "Linux (UI Preview Mode)" }));
            ui.label(format!("Secure Boot: {}", if self.snapshot.secure_boot_enabled { "Enabled" } else { "Disabled / Unknown" }));
            let fs_str = match self.snapshot.fast_startup_enabled {
                Some(true) => "ENABLED (recommended: disable in Control Panel before rw NTFS mounts)",
                Some(false) => "Disabled (safe)",
                None => "Unknown",
            };
            ui.label(format!("Windows Fast Startup: {fs_str}"));
            ui.add_space(6.0);
            ui.label(RichText::new("Detected Drives:").strong());
            for d in &self.snapshot.disks {
                ui.label(format!("• {}", d.display_name()));
            }
        });
        ui.add_space(10.0);
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Building Your Own Distro Bundle").strong());
            ui.label(
                RichText::new("Run distro-builder/arch-cachyos/build-distro.sh on Linux to generate a ready-to-import WinLux bundle (rootfs.img.zst + winlux-manifest.json + winlux-grubx64.efi).")
                    .color(Color32::from_rgb(175, 185, 195)),
            );
            ui.add_space(4.0);
            ui.label(RichText::new("sudo ./distro-builder/arch-cachyos/build-distro.sh --distro cachyos --desktop kde --size-gib 14").monospace().size(11.5));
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
            .exact_width(190.0)
            .frame(egui::Frame::new().fill(Color32::from_rgb(30, 33, 38)).inner_margin(10.0))
            .show(ctx, |ui| self.render_sidebar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(35, 38, 41)).inner_margin(18.0))
            .show(ctx, |ui| {
                if let Some(msg) = self.toast.clone() {
                    ui.horizontal(|ui| {
                        ui.colored_label(Color32::from_rgb(61, 174, 233), &msg);
                        if ui.small_button("Dismiss").clicked() {
                            self.toast = None;
                        }
                    });
                    ui.add_space(6.0);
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
        .fill(Color32::from_rgb(43, 47, 52))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(68, 73, 79)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(12.0)
}

fn status_badge(ui: &mut egui::Ui, label: &str, ok: bool) {
    let col = if ok { Color32::from_rgb(39, 174, 96) } else { Color32::from_rgb(130, 142, 154) };
    let mark = if ok { "✓" } else { "○" };
    ui.label(RichText::new(format!("{mark} {label}")).size(11.0).color(col));
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = Color32::from_rgb(35, 38, 41);
    visuals.panel_fill = Color32::from_rgb(35, 38, 41);
    visuals.selection.bg_fill = Color32::from_rgb(29, 78, 104);
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(61, 174, 233));
    ctx.set_visuals(visuals);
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
            .with_inner_size([860.0, 580.0])
            .with_min_inner_size([740.0, 500.0])
            .with_title("WinLux — Universal Linux-on-Windows Launcher"),
        ..Default::default()
    };
    eframe::run_native(
        "WinLux",
        options,
        Box::new(|cc| Ok(Box::new(WinLuxApp::new(cc)))),
    )
}
