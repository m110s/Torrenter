use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::{get_transmission_client, update_client_session_id};

use torrenter_core::details::{effective_limits, global_limits, LEGEND_LIMIT, LEGEND_TURTLE};

use crate::ui::torrent_list::types::LIMIT_ICON_NAME;
use torrenter_core::why::SeedGoal;

use crate::ui::seed_goal::SeedGoalRow;

use super::facts::{pair, prefix_icon, tile};
use super::speed_chart::TorrentSpeedChart;

const TURTLE_ICON: &str = "torrenter-turtle-symbolic";

#[derive(Clone)]
pub struct LimitsWidgets {
    global_down: libadwaita::ActionRow,
    global_up: libadwaita::ActionRow,
    turtle_down: libadwaita::ActionRow,
    turtle_up: libadwaita::ActionRow,
    chart: TorrentSpeedChart,
    seed_goal: SeedGoalRow,
}

/// Globalni limiti i kornjača (panel ostaje prikazan i kad se promene) i grafikon. Limite samog
/// torrenta ne diramo — menja ih korisnik u ovom tabu, možda baš sada kuca vrednost.
pub fn update_limits_widgets(widgets: &LimitsWidgets, torrent: &TorrentInfo) {
    let Some(config) = crate::ui::window::app_config() else { return };
    let config = config.borrow();
    let (global_down, global_up) = global_limits(&config);
    let text = |limit: Option<u32>| limit.map_or("Unlimited".to_string(), |l| format!("{} KB/s", l));
    widgets.global_down.set_subtitle(&text(global_down));
    widgets.global_up.set_subtitle(&text(global_up));

    let turtle = crate::ui::status_bar::alt_speed();
    let turtle_text = |limit: Option<u32>| match (turtle, limit) {
        (Some(turtle), Some(limit)) => {
            format!("{} KB/s • {}", limit, if turtle.enabled { "On" } else { "Off" })
        }
        _ => "Unknown".to_string(),
    };
    widgets.turtle_down.set_subtitle(&turtle_text(turtle.map(|t| t.down)));
    widgets.turtle_up.set_subtitle(&turtle_text(turtle.map(|t| t.up)));

    widgets.seed_goal.set(Some(SeedGoal::of(torrent)));

    let (down, up) = effective_limits(torrent, (global_down, global_up), turtle);
    widgets.chart.update_limits(down, up);
}

pub fn create_limits_page_with_refs(
    torrent: &TorrentInfo,
    transmission_url: &str,
) -> (libadwaita::PreferencesPage, LimitsWidgets) {
    let page = libadwaita::PreferencesPage::new();

    // Prvi i na istom mestu kao u Info tabu; rasteže se da popuni visinu taba
    let chart = TorrentSpeedChart::new(torrent.id);
    let chart_group = libadwaita::PreferencesGroup::builder().title("Torrent Speed").build();
    chart_group.add(&chart.root);
    page.add(&chart_group);

    // --- Torrent Speed Limits ---
    let torrent_group = libadwaita::PreferencesGroup::new();
    torrent_group.set_title("Torrent Limits");

    let torrent_id = torrent.id;
    let transmission_url = transmission_url.to_string();

    // Download limit switch + entry
    let dl_switch = libadwaita::SwitchRow::builder()
        .title("Limit download speed")
        .active(torrent.download_limit_enabled)
        .build();

    let dl_entry = libadwaita::EntryRow::builder()
        .title("Download speed limit (KB/s)")
        .text(torrent.download_limit.to_string())
        .sensitive(torrent.download_limit_enabled)
        .build();

    // Upload limit switch + entry
    let ul_switch = libadwaita::SwitchRow::builder()
        .title("Limit upload speed")
        .active(torrent.upload_limit_enabled)
        .build();

    let ul_entry = libadwaita::EntryRow::builder()
        .title("Upload speed limit (KB/s)")
        .text(torrent.upload_limit.to_string())
        .sensitive(torrent.upload_limit_enabled)
        .build();

    // Connect dl_switch to dl_entry sensitivity
    dl_switch.bind_property("active", &dl_entry, "sensitive").build();

    // Connect ul_switch to ul_entry sensitivity
    ul_switch.bind_property("active", &ul_entry, "sensitive").build();

    // Apply changes on any modification
    let apply = |dl_switch: &libadwaita::SwitchRow,
                 dl_entry: &libadwaita::EntryRow,
                 ul_switch: &libadwaita::SwitchRow,
                 ul_entry: &libadwaita::EntryRow,
                 transmission_url: &str,
                 torrent_id: i32| {
        let dl_limit = if dl_switch.is_active() {
            dl_entry.text().parse::<u32>().ok().filter(|&v| v >= 1)
        } else {
            None
        };

        let ul_limit = if ul_switch.is_active() {
            ul_entry.text().parse::<u32>().ok().filter(|&v| v >= 1)
        } else {
            None
        };

        let transmission_url = transmission_url.to_string();
        crate::TOKIO_RUNTIME.spawn(async move {
            if let Ok(mut client) = get_transmission_client(&transmission_url) {
                match client.set_torrent_speed_limits(torrent_id, dl_limit, ul_limit).await {
                    // Lista odmah prikaže / skloni ikonicu limita (bez čekanja ciklusa od 2 s)
                    Ok(_) => crate::ui::torrent_list::trigger_immediate_refresh(),
                    Err(e) => eprintln!("Failed to set torrent speed limits: {}", e),
                }
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(&transmission_url, session_id.clone());
                }
            }
        });
    };

    // Redovi se međusobno drže samo slabo: stranica se pravi za svaki izabrani torrent, pa bi
    // jaka referenca ostavila sva četiri reda u memoriji posle svake promene izbora.

    // dl_switch clicked
    dl_switch.connect_active_notify({
        let dl_entry = dl_entry.downgrade();
        let ul_switch = ul_switch.downgrade();
        let ul_entry = ul_entry.downgrade();
        let transmission_url = transmission_url.clone();
        move |dl_switch| {
            let (Some(dl_entry), Some(ul_switch), Some(ul_entry)) =
                (dl_entry.upgrade(), ul_switch.upgrade(), ul_entry.upgrade())
            else {
                return;
            };
            apply(dl_switch, &dl_entry, &ul_switch, &ul_entry, &transmission_url, torrent_id);
        }
    });

    // dl_entry changed
    dl_entry.connect_changed({
        let dl_switch = dl_switch.downgrade();
        let ul_switch = ul_switch.downgrade();
        let ul_entry = ul_entry.downgrade();
        let transmission_url = transmission_url.clone();
        move |dl_entry| {
            let (Some(dl_switch), Some(ul_switch), Some(ul_entry)) =
                (dl_switch.upgrade(), ul_switch.upgrade(), ul_entry.upgrade())
            else {
                return;
            };
            let text = dl_entry.text();
            if text.is_empty() || text.parse::<u32>().is_ok() {
                dl_entry.remove_css_class("error");
                if dl_switch.is_active() {
                    apply(&dl_switch, dl_entry, &ul_switch, &ul_entry, &transmission_url, torrent_id);
                }
            } else {
                dl_entry.add_css_class("error");
            }
        }
    });

    // ul_switch clicked
    ul_switch.connect_active_notify({
        let dl_switch = dl_switch.downgrade();
        let dl_entry = dl_entry.downgrade();
        let ul_entry = ul_entry.downgrade();
        let transmission_url = transmission_url.clone();
        move |ul_switch| {
            let (Some(dl_switch), Some(dl_entry), Some(ul_entry)) =
                (dl_switch.upgrade(), dl_entry.upgrade(), ul_entry.upgrade())
            else {
                return;
            };
            apply(&dl_switch, &dl_entry, ul_switch, &ul_entry, &transmission_url, torrent_id);
        }
    });

    // ul_entry changed
    ul_entry.connect_changed({
        let dl_switch = dl_switch.downgrade();
        let dl_entry = dl_entry.downgrade();
        let ul_switch = ul_switch.downgrade();
        let transmission_url = transmission_url.clone();
        move |ul_entry| {
            let (Some(dl_switch), Some(dl_entry), Some(ul_switch)) =
                (dl_switch.upgrade(), dl_entry.upgrade(), ul_switch.upgrade())
            else {
                return;
            };
            let text = ul_entry.text();
            if text.is_empty() || text.parse::<u32>().is_ok() {
                ul_entry.remove_css_class("error");
                if ul_switch.is_active() {
                    apply(&dl_switch, &dl_entry, &ul_switch, ul_entry, &transmission_url, torrent_id);
                }
            } else {
                ul_entry.add_css_class("error");
            }
        }
    });

    torrent_group.add(&dl_switch);
    torrent_group.add(&dl_entry);
    torrent_group.add(&ul_switch);
    torrent_group.add(&ul_entry);
    let seed_goal = crate::ui::seed_goal::torrent_row(torrent);
    torrent_group.add(&seed_goal.row);
    page.add(&torrent_group);

    // Globalni limiti i kornjača, samo za čitanje
    let global_group = libadwaita::PreferencesGroup::builder().title("Global Speed Limits").build();
    let global_down = tile("Download", "go-down-symbolic");
    let global_up = tile("Upload", "go-up-symbolic");
    let turtle_down = tile("Turtle Download", TURTLE_ICON);
    let turtle_up = tile("Turtle Upload", TURTLE_ICON);
    global_group.add(&pair(&global_down, &global_up));
    global_group.add(&pair(&turtle_down, &turtle_up));
    page.add(&global_group);

    // Legenda: iste ikonice kao u listi i u statusnoj traci
    let legend_group = libadwaita::PreferencesGroup::builder().title("Legend").build();
    let entry = |title: &str, text: &str, tooltip: &str, icon: &str, class: &str| {
        let row = libadwaita::ActionRow::builder()
            .title(title)
            .subtitle(text)
            .title_lines(1)
            .subtitle_lines(1)
            .tooltip_text(tooltip)
            .build();
        prefix_icon(&row, icon, class);
        row
    };
    legend_group.add(&pair(
        &entry("Own limit", "Icon in the list", LEGEND_LIMIT, LIMIT_ICON_NAME, "limit-indicator"),
        &entry("Turtle mode", "In the status bar", LEGEND_TURTLE, TURTLE_ICON, "status-icon"),
    ));
    page.add(&legend_group);

    let widgets = LimitsWidgets { global_down, global_up, turtle_down, turtle_up, chart, seed_goal };
    update_limits_widgets(&widgets, torrent);
    (page, widgets)
}
