// styles.rs - GTK CSS

use std::sync::atomic::{AtomicBool, Ordering};

// Prati da li je CSS provider za skrivanje tooltipa trenutno aktivan
static TOOLTIPS_HIDDEN: AtomicBool = AtomicBool::new(false);

thread_local! {
    // Čuva referenku na aktivni provider dok je aktivan — uklanjanje zahteva istu referenku
    static TOOLTIP_HIDE_PROVIDER: std::cell::RefCell<Option<gtk::CssProvider>> =
        const { std::cell::RefCell::new(None) };
}

/// Sakrije sve tooltipe na ekranu (dodaje CSS override)
pub fn hide_all_tooltips() {
    if TOOLTIPS_HIDDEN.swap(true, Ordering::SeqCst) {
        return; // Već skriveni
    }
    if let Some(display) = gtk::gdk::Display::default() {
        let provider = gtk::CssProvider::new();
        provider.load_from_string("tooltip { opacity: 0; }");
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
        TOOLTIP_HIDE_PROVIDER.with(|cell| {
            *cell.borrow_mut() = Some(provider);
        });
    }
}

/// Vraća tooltipe na normalno (uklanja CSS override)
pub fn show_all_tooltips() {
    if !TOOLTIPS_HIDDEN.swap(false, Ordering::SeqCst) {
        return; // Već vidljivi
    }
    if let Some(display) = gtk::gdk::Display::default() {
        TOOLTIP_HIDE_PROVIDER.with(|cell| {
            if let Some(provider) = cell.borrow_mut().take() {
                gtk::style_context_remove_provider_for_display(&display, &provider);
            }
        });
    }
}

pub fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(MAIN_CSS);

    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().expect("Could not connect to a display."),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

// KOMPLETAN CSS SA SVIM STILOVIMA - JEDNA DEFINICIJA
pub const MAIN_CSS: &str = r#"
/* Progress bar stilovi */
progressbar {
    min-height: 6px;
    margin-top: 2px;
}

progressbar trough {
    background-color: alpha(currentColor, 0.15);
    border-radius: 3px;
}

progressbar progress {
    border-radius: 3px;
    transition: all 300ms ease;
}

/* NOVO - dodaj ovo: */
/*
progressbar.downloading progress {
    background-color: @accent_bg_color;
}

progressbar.seeding progress {
    background-color: @success_color;
}

progressbar.paused progress {
    background-color: @warning_color;
}
+/
/* NOVO - dodaj ovo umesto starog: */
progressbar.downloading progress {
    background-color: alpha(@accent_bg_color, 0.7); /* Bleđa accent za downloading */
}

progressbar.seeding progress {
    background-color: @accent_bg_color; /* Puna accent za completed/seeding */
}

progressbar.paused progress {
    background-color: alpha(@accent_bg_color, 0.4); /* Još bleđa accent za paused */
}

progressbar.queued progress {
    background-color: alpha(@accent_bg_color, 0.5); /* Srednje bleđa accent za queued */
}

/* Custom OSD debljina */
progressbar.osd {
    min-height: 4px;
}

progressbar.osd trough {
    min-height: 4px;
}

progressbar.osd progress {
    min-height: 4px;
}

.downloading progressbar progress {
    animation: pulse 2s ease-in-out infinite alternate;
}

@keyframes pulse {
    0% { opacity: 0.8; }
    100% { opacity: 1.0; }
}

/* Zaglavlje sekcije sa strelicom i brojem (klik sklapa / otvara sekciju) */
.section-header .section-header-text {
    margin: 0;
}
.section-header image {
    opacity: 0.6;
}
.section-header:hover image,
.section-header:hover .section-header-text {
    opacity: 1;
}
.section-count {
    font-size: 0.8em;
    font-weight: 600;
    min-width: 12px;
    padding: 0 6px;
    border-radius: 999px;
    background-color: alpha(currentColor, 0.1);
    border: 1px solid alpha(currentColor, 0.15);
    opacity: 0.8;
}

/* Choose Files: označeni fajlovi ne staju u izabrani folder */
.not-enough-space .subtitle {
    color: @error_color;
    opacity: 1;
}

/* Oznaka stanja posle imena torrenta (Error / Verifying / Fetching metadata / Stalled) */
.status-badge {
    font-size: 0.8em;
    font-weight: normal;
    padding: 0 7px;
    border-radius: 999px;
    border: 1px solid alpha(currentColor, 0.35);
    background-color: alpha(currentColor, 0.1);
}
.status-badge.badge-error { color: @error_color; }
.status-badge.badge-accent { color: @accent_color; }
.status-badge.badge-dim { color: alpha(@window_fg_color, 0.65); }

/* Torrent container stilovi */
.torrent-container {
    margin-left: 24px;
    margin-right: 24px;
    margin-top: 4px;
    margin-bottom: 2px;
    padding: 6px 12px;  /* Smanjeno sa 8px na 6px za kompaktniji izgled */
    border-radius: 12px;
    background-color: @card_bg_color;
    border: 1px solid alpha(currentColor, 0.15);
    /* 3D efekat - suptilna senka */
    box-shadow:
        0 1px 3px alpha(black, 0.08),
        0 1px 2px alpha(black, 0.06);
    transition: all 0.2s ease;
}

/* Hover efekat - blago podigne box */
.torrent-frame:hover > .torrent-container {
    box-shadow:
        0 2px 6px alpha(black, 0.12),
        0 2px 4px alpha(black, 0.08);
    transform: translateY(-1px);
}

/* Ukloni separator između redova u torrent grupi */
.torrent-container row:not(:last-child) {
    border-bottom: none;
}

.torrent-container row {
    border-bottom: none;
}

/* Progress bar red bez padding-a */
.progress-row {
    padding: 0;
    margin: 0;
    min-height: 0;
}

.progress-row > * {
    padding: 0;
    margin: 0;
}

/* Status bar font stilovi */
.status-bar-text {
    font-size: 14px;
    font-weight: 500;
}

/* Section header stilovi - smanji font i poravnaj */
.section-header-text {
    font-size: 13px;
    font-weight: 600;
    margin-left: 16px;
    margin-top: 8px;
    margin-bottom: 4px;
    opacity: 0.8;
}

/* Delete button styling */
.delete-button {
    color: #c01c28;
    transition: all 0.2s ease;
}

.delete-button:hover {
    background-color: alpha(#c01c28, 0.15);
}

/* Kanta u svakom redu trackera: siva, crvena tek na hover (inače bi cela kolona bila crvena) */
.tracker-delete { opacity: 0.55; }

.tracker-delete:hover,
.tracker-delete:focus-visible {
    opacity: 1;
    color: @error_color;
    background-color: alpha(@error_color, 0.15);
}

/* Trackers tab: sivo dugme Add Tracker, boja samo u tekstu i na hover */
.tracker-button { background-color: alpha(@window_fg_color, 0.08); }

.tracker-button.add { color: @accent_color; }
.tracker-button.add:hover { background-color: alpha(@accent_color, 0.18); }
.tracker-button.add:active { background-color: alpha(@accent_color, 0.28); }

/* Header indikator (filter/search) — aktivan kada je filter uključen ili
   search polje popunjeno: ikona u accent boji da se istakne */
.header-indicator-active,
menubutton.header-indicator-active > button {
    color: @accent_color;
    font-weight: bold;
}

/* Piece map panel: "Close" dugme (zatvara samo panel) */
.close-panel-btn {
    color: @error_color;
    font-weight: bold;
}

.close-panel-btn:hover {
    background-color: alpha(@error_color, 0.12);
}

/* Panel sa sajtom: štit je plav dok blokira reklame, čioda dok je tab pinovan */
.site-shield:checked,
.site-pin:checked {
    color: @accent_color;
    background: none;
}

/* Status ikone u accent boji */
.status-icon {
    color: @accent_color;
}

/* Rotacija za download ikone - 90° u smeru kazaljke */
.status-icon-download {
    color: @accent_color;
    transform: rotate(90deg);
}

/* Rotacija za upload ikone - 90° suprotno od kazaljke */
.status-icon-upload {
    color: @accent_color;
    transform: rotate(-90deg);
}

/* Action button ikone u accent boju */
/* Boksić sa dugmadima preko desnog kraja reda, vidi se samo na hover (row.rs) */
.row-actions {
    margin-right: 34px;
    margin-bottom: 14px;  /* na sredini između gornje ivice kartice i trake napretka */
    padding: 3px;
    border-radius: 12px;
    background-color: @popover_bg_color;
    border: 1px solid alpha(currentColor, 0.15);
    box-shadow: 0 1px 4px alpha(black, 0.18);
    opacity: 0;
    transition: opacity 0.12s ease;
}

.row-actions.shown {
    opacity: 1;
}

/* Dugmad u redu torrenta (Adwaita: 34 px) */
.row-button {
    min-width: 30px;
    min-height: 30px;
    padding: 0;
}

/* Dugme Play u Files tabu: veće od ikonica ispod, a tekst ostaje u istoj koloni */
.play-button {
    min-width: 30px;
    min-height: 30px;
    padding: 0;
    margin: 0 -5px;
}

.action-button {
    color: @accent_color;
    transition: all 0.2s ease;
}

.action-button:hover {
    background-color: alpha(@accent_color, 0.1);
}

/* Ikonica limita brzine (torrent ima sopstveni limit) — narandžasta, u svetloj i tamnoj temi */
.limit-indicator {
    color: #e66100;
}

/* Limiti brzine u statusnoj traci: reč i ikonica u boji onoga što važi */
.speed-menu > button {
    padding-left: 8px;
    padding-right: 8px;
}

.speed-menu .limited {
    color: @accent_color;
}

.speed-menu .turtle {
    color: @error_color;
}

/* Normal | Turtle: ime i ispod njega limiti */
.limit-choice toggle {
    padding: 6px 8px;
}

.speed-popover > contents {
    padding: 12px;
}

/* Klizač do ivica: prva i poslednja oznaka inače odu van njega */
.speed-popover scale {
    padding: 8px 12px 4px 12px;
}

.limit-indicator:hover {
    background-color: alpha(#e66100, 0.1);
}

/* Stopiran torrent - bleđi prikaz */
.torrent-stopped {
    opacity: 0.6;
}

/* Buttons inside stopped torrents should have full opacity */
.torrent-stopped button {
    opacity: 1.0;
}

/* Torrent Add Dialog - Drag & Drop stilovi */
.torrent-drop-area {
    border: 3px dashed alpha(currentColor, 0.3);
    border-radius: 12px;
    padding: 16px;
    background: alpha(currentColor, 0.02);
    transition: all 0.3s ease;
}

.torrent-drop-area:hover {
    border-color: @accent_color;
    background: alpha(@accent_color, 0.05);
}

.torrent-drop-active {
    border-color: @accent_color;
    background-color: alpha(@accent_color, 0.12);
    transform: scale(1.02);
}

/* Naslov u dva reda: malo prostora iznad i ispod njega */
.choose-files-dialog headerbar {
    min-height: 58px;
}

/* Ostatak razmaka je ispod kartice sa folderom, van skrola (choose_files.rs) */
.choose-files-page > scrolledwindow > viewport > clamp > box {
    margin-top: 12px;
}

/* Cancel / Add iste širine kao isprekidani okvir (margina content_box-a u add_torrent.rs) */
.add-torrent-dialog .response-area {
    margin-left: 16px;
    margin-right: 16px;
}

/* Iste visine kao Browse files (36 px) */
.add-torrent-dialog .response-area > button {
    padding-top: 6px;
    padding-bottom: 6px;
    border-radius: 9px;
}

.add-torrent-dialog checkbutton {
    padding-left: 0;
}

.drop-icon {
    font-size: 32px;
    opacity: 0.7;
}

.drop-main-text {
    font-size: 16px;
    font-weight: 500;
    opacity: 0.8;
}

.drop-or-text {
    font-size: 12px;
    opacity: 0.6;
    margin-top: 4px;
    margin-bottom: 4px;
}

.drop-desc-text {
    font-size: 11px;
    opacity: 0.5;
    margin-top: 8px;
}

.file-selected {
    font-size: 11px;
    font-weight: 500;
    opacity: 0.8;
    color: @accent_color;
}

/* Preferences: četiri taba sa celim natpisima i uz Adwaita Sans */
.settings-dialog viewswitcher.wide button > stack > box.wide {
    padding-left: 6px;
    padding-right: 6px;
}

/* Settings window padding */
window.preferences > headerbar + * {
    padding-top: 20px;
}

/* Connection test result styling */
.success {
    color: @success_color;
}

/* ETA završenog torrenta („Finished“) — bez zatamnjenja podnaslova, da se zelena vidi */
row.eta-finished .subtitle,
label.eta-finished {
    color: @success_color;
    opacity: 1;
}

.error {
    color: @error_color;
}

/* Properties dialog tab accent colors */
.accent-tab tab {
    color: @accent_color;
}

.accent-tab tab image {
    color: @accent_color;
}

/* Alternative approach - target PreferencesPage tabs directly */
preferencespage tab image {
    color: @accent_color;
}

/* libadwaita ViewSwitcher styling for tab icons */
viewswitcher button image {
    color: @accent_color;
}

/* Stack switcher styling */
stackswitcher button image {
    color: @accent_color;
}

/* Custom torrent title font size - između "heading" (11px) i "title-4" (14px) */
.torrent-title {
    font-size: 11pt;
    font-weight: bold;
}

/* Meniji Sort / Filter u header-u: redovi sa kvačicom bez okvira levo */
.check-menu > contents {
    padding: 6px;
    min-width: 180px;
}

.check-menu button.check-row {
    padding: 6px 10px;
    font-weight: normal;
}

.check-menu separator {
    margin: 6px 0;
}

/* Sidebar: dva ActionRow-a jedan pored drugog, svaki u sopstvenom ListBox-u
   (libadwaita zahteva ListBox kao roditelja) — lista bez sopstvene pozadine */
.inline-row-list {
    background: none;
    color: inherit;
}

/* Adwaita daje "list > row { padding: 2px }" — ukloni da red izgleda kao ranije u GtkBox-u */
.inline-row-list > row {
    padding: 0;
}

/* Glavna lista (GtkListView): red je samo nosač kartice .torrent-container — bez Adwaita
   podloge za hover / pritisak / selekciju (izabran red prikazuje sama kartica,
   .torrent-container.selected); razmak isti kao ranije u ListBox-u (list > row) */
listview.torrent-list {
    background-color: var(--window-bg-color);
    color: var(--window-fg-color);
}

listview.torrent-list > row,
listview.torrent-list > row:hover,
listview.torrent-list > row:active,
listview.torrent-list > row:selected,
listview.torrent-list > row:selected:hover {
    background: none;
    padding: 2px;
}

/* Dugme za izgled bočne trake (Classic ↔ Tabs) — kao oznaka engine-a u MKV Processor-u */
button.layout-switch {
    min-height: 0;
    margin-top: 2px;
    margin-bottom: 2px;
    padding: 2px 5px;
    border-radius: 4px;
    font-size: 1em;
    font-weight: 500;
    color: @accent_color;
    background-color: alpha(@accent_color, 0.12);
    box-shadow: inset 0 0 0 1px alpha(@accent_color, 0.3);
}

button.layout-switch:hover {
    background-color: alpha(@accent_color, 0.2);
    box-shadow: inset 0 0 0 1px @accent_color;
}

button.layout-switch:active {
    background-color: alpha(@accent_color, 0.3);
}

/* Tabovi u sidebar-u — standardni AdwInlineViewSwitcher, ista mera kao u gsubtitler-u i
   mkv-processor-u: 40px = 2 × 3px padding grupe + 34px toggle, ikonice u accent boji */
.sidebar-switcher toggle-group > toggle {
    min-height: 34px;
}

.sidebar-switcher toggle-group > toggle image {
    color: @accent_color;
}

/* Properties stranice: kartice u ravni sa ostalim karticama sidebar-a. Stranica je po 6px
   šira sa obe strane da ScrolledWindow ne odseče senku kartice */
.properties-pages {
    min-width: 12px;
    margin-left: -6px;
    margin-right: -6px;
}

.properties-pages preferencespage > scrolledwindow > viewport > clamp > box {
    margin: 16px 6px 8px;
    border-spacing: 16px;
}

/* Port u zaglavlju Peers taba: red ostaje iste visine kao naslov */
button.port-status {
    min-height: 0;
    padding: 0 6px;
    margin: -2px 0;
    font-weight: normal;
}

/* Meni ⋯ u zaglavlju spiska fajlova: isto */
menubutton.select-menu > button {
    min-height: 24px;
    min-width: 24px;
    padding: 0;
    margin: -2px 0;
}

/* Tačkica stanja ispred teksta (set_status_dot): na samom label-u, u naslovu reda, ili u
   podnaslovu (.dot-subtitle) */
label.status-dot,
row.status-dot:not(.dot-subtitle) label.title,
row.status-dot.dot-subtitle label.subtitle {
    padding-left: 14px;
    background-image: radial-gradient(circle, alpha(currentColor, 0.45) 3px, transparent 4px);
    background-size: 8px 8px;
    background-position: left center;
    background-repeat: no-repeat;
}

label.status-dot.dot-ok,
row.status-dot.dot-ok:not(.dot-subtitle) label.title,
row.status-dot.dot-ok.dot-subtitle label.subtitle {
    background-image: radial-gradient(circle, mix(@success_color, @success_bg_color, 0.5) 3px, transparent 4px);
}

label.status-dot.dot-bad,
row.status-dot.dot-bad:not(.dot-subtitle) label.title,
row.status-dot.dot-bad.dot-subtitle label.subtitle {
    background-image: radial-gradient(circle, alpha(@error_color, 0.75) 3px, transparent 4px);
}

label.status-dot.dot-warning,
row.status-dot.dot-warning:not(.dot-subtitle) label.title,
row.status-dot.dot-warning.dot-subtitle label.subtitle {
    background-image: radial-gradient(circle, #e66100 3px, transparent 4px);
}

/* Prigušen tekst bez opacity, da tačkica ostane u punoj boji */
label.dot-dim,
row.status-dot.dot-subtitle label.subtitle {
    opacity: 1;
    color: alpha(currentColor, 0.6);
}

/* Kartica bez redova (brojevi u Peers, grafikon torrenta, statistika na dnu) */
.fact-card {
    padding: 12px;
}

.totals-card {
    padding: 14px 12px;
}

/* Ime izabranog torrenta: podebljano kao u listi */
row.why-row label.title {
    font-weight: bold;
}

/* Info › ime torrenta: opis problema umesto foldera */
row.problem-error .subtitle {
    color: @error_color;
    opacity: 1;
}

row.problem-warning .subtitle {
    color: @warning_color;
    opacity: 1;
}

/* „Ask Again“, „Start Now“… uz razlog zašto torrent stoji: niže od reda, da ga ne podigne */
.why-button {
    color: @accent_color;
    min-height: 26px;
    padding: 0 8px;
}

/* What to fix (ui/fixes.rs): dugme u zaglavlju i lista problema */
.fix-button > button {
    color: @warning_color;
}

.fix-button.serious > button {
    color: @error_color;
}

.fix-actions button {
    min-height: 26px;
    padding: 0 10px;
}

/* Pločice iznad liste (ui/tiles.rs): iste margine kao kartice u listi */
.overview-tiles {
    margin: 4px 26px 14px 26px;
}

.overview-tile {
    padding: 8px 10px;
    border: 1px solid alpha(currentColor, 0.15);
}

.tile-value {
    font-size: 1.25em;
    font-weight: 700;
}

/* Today: dva broja u jednoj pločici */
.tile-value-pair {
    font-size: 1.05em;
    font-weight: 700;
}

/* Lista koja se skroluje u kartici (trackeri u Peers tabu, Files): pozadinu daje kartica */
list.card-list { background: none; }
list.tracker-list > row,
list.card-list > row {
    border-bottom: 1px solid var(--card-shade-color);
}

/* Properties › Peers: GtkListView koji izgleda kao boxed-list (pozadinu i zaobljene ivice
   daje ScrolledWindow .card) — redovi bez hover-a, sa razdelnikom kao u boxed-list-u */
listview.peer-list {
    background: none;
    color: inherit;
}

listview.peer-list > row {
    padding: 2px;
    border-bottom: 1px solid var(--card-shade-color);
}

listview.peer-list > row:last-child {
    border-bottom-color: transparent;
}

/* Selektovani torrent - vizuelna indikacija */
.torrent-container.selected {
    background-color: alpha(@accent_bg_color, 0.12);
    border: 1px solid alpha(@accent_bg_color, 0.7);
}

/* Ukloni sve fokus indikatore - globalno za sve widgete (osim search entry) */
*:not(entry) {
    outline-width: 0px;
    outline-style: none;
}

*:focus:not(entry),
*:focus-within:not(entry) {
    outline-width: 0px;
    outline-style: none;
}

/* Font za ime fajla u sidebar-u */
.torrent-file-name .subtitle {
    font-weight: 450;
}

/* ========== TOOLTIPS ========== */
/* Boje su Adwaita podrazumevane (ranije tamna akcentna boja — sa žutom / zelenom
   akcentnom bojom podloga je bila mutna); menja se samo oblik: veći radius i padding */
tooltip {
    border-radius: 10px;
    padding: 16px 16px;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.2);
}

/* Popover menu items - normal weight */
popover.background button.flat label {
    font-weight: normal;
}

/* Accent color for symbolic icons */
.accent-color {
    color: @accent_color;
}

"#;
