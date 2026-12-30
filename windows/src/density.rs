//! Mere bočne trake u izgledu Tabs. Info i Limits imaju stalan broj redova, pa se visina reda
//! i razmaci računaju iz visine prozora: svi tabovi popune traku i nijedan se ne skroluje.
//! U niskom prozoru se prvo zbiju redovi, zatim nestaje grafikon torrenta, a tek ispod toga tab
//! mora da se skroluje. Session Speed je u traci samo kad pločica iznad liste nema.
//!
//! Sve mere su u px pri tekstu od 14 px (`fluent::s`).

use crate::fluent::s;
use gpui_kit::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// Prored: Segoe UI staje u 1,3, a podrazumevani (1,618) ostavlja redove previsokim
pub const LINE_HEIGHT: f32 = 1.3;
/// Naslov kartice
pub const TITLE: f32 = 20.;
/// Tabovi iznad sadržaja (`widgets::sidebar_tabs`)
const TABS: f32 = 46.;
/// Info: General 4, Transfer 2, Timeline 2. Limits: torrent 5, Global 2, Legend 1.
const ROWS: f32 = 8.;
/// Tri kartice sa redovima, svaka sa ivicom od 1 px gore i dole, i 4 linije između redova u
/// Limits (tamo su van visine reda)
const CARD_BORDERS: f32 = 10.;
/// Session Speed bez reda sa brzinama: grafikon, razmak ispod njega, ivice
const SESSION_CHART: f32 = 40.;
/// Kartica Session / Total: natpis, dva reda krupnih brojeva, razmaci, padding, ivice
const TOTALS: f32 = TOTALS_CAPTION + 2. * (TOTALS_VALUE + TOTALS_GAP) + 2. * TOTALS_PADDING + 2.;
pub const TOTALS_CAPTION: f32 = 18.;
pub const TOTALS_VALUE: f32 = 23.;
pub const TOTALS_GAP: f32 = 8.;
pub const TOTALS_PADDING: f32 = 14.;

/// Od ove visine kartice iznad stubića stoji i trenutna brzina krupnim slovima (Linux:
/// `BIG_SPEED_HEIGHT` u speed_chart.rs)
const BIG_SPEED: f32 = 106.;

/// Da li je Session Speed u traci (kad pločica iznad liste nema)
static SESSION_SPEED: AtomicBool = AtomicBool::new(true);

pub fn set_session_speed(shown: bool) {
    SESSION_SPEED.store(shown, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Density {
    /// Visina reda (naslov i vrednost)
    pub row: f32,
    /// Između kartica
    pub gap: f32,
    /// Između naslova i kartice
    pub title_gap: f32,
    pub top: f32,
    pub bottom: f32,
    /// Najmanja visina kartice sa grafikonom torrenta; `None` = nema mesta za nju
    pub chart: Option<f32>,
    /// Kartica je dovoljno visoka i za trenutnu brzinu krupnim slovima
    pub big_speed: bool,
}

impl Density {
    /// `t`: 0 = najzbijenije, 1 = najprostranije
    fn at(t: f32, chart: bool) -> Self {
        let mix = |low: f32, high: f32| low + (high - low) * t;
        Self {
            row: mix(43., 57.),
            gap: mix(8., 16.),
            title_gap: mix(5., 10.),
            top: mix(8., 14.),
            bottom: mix(6., 12.),
            chart: chart.then(|| mix(62., 100.)),
            big_speed: false,
        }
    }

    /// Visina prozora u koju sve staje
    fn window_height(&self, session_speed: bool) -> f32 {
        let title = TITLE + self.title_gap;
        let page = self.top + self.bottom + 3. * title + 2. * self.gap + ROWS * self.row + CARD_BORDERS
            + self.chart.map_or(0., |chart| title + chart + self.gap);
        let speed = if session_speed { title + self.row + SESSION_CHART + self.title_gap } else { 0. };
        let session = self.top + speed + TOTALS + self.bottom;
        crate::HEADER_HEIGHT + TABS + page + session
    }

    fn for_height(height: f32, session_speed: bool) -> Self {
        let chart = height >= Self::at(0., true).window_height(session_speed);
        // Visina je linearna po `t`
        let (low, high) = (Self::at(0., chart).window_height(session_speed), Self::at(1., chart).window_height(session_speed));
        Self::at(((height - low) / (high - low)).clamp(0., 1.), chart)
    }

    /// Stvarna visina kartice sa grafikonom: ona dobija sav višak
    fn chart_card(&self, height: f32, session_speed: bool) -> f32 {
        self.chart.map_or(0., |chart| chart + (height - self.window_height(session_speed)).max(0.))
    }

    pub fn of(window: &Window) -> Self {
        let scale = f32::from(window.rem_size()) / 14.;
        let height = f32::from(window.viewport_size().height) / scale;
        // 2 px rezerve za ono što nema svoju meru (linije oko teksta)
        let session_speed = SESSION_SPEED.load(Ordering::Relaxed);
        let mut density = Self::for_height(height - 2., session_speed);
        density.big_speed = density.chart_card(height - 2., session_speed) >= BIG_SPEED;
        density.whole_pixels(scale * window.scale_factor())
    }

    /// Mere naniže na cele piksele ekrana (Windows na 125 % ili 150 %): razlomljene bi se pri crtanju zaokružile naviše i zajedno
    /// prešle visinu taba za po koji piksel. Višak popuni grafikon.
    fn whole_pixels(self, scale: f32) -> Self {
        let floor = |value: f32| (value * scale).floor() / scale;
        Self {
            row: floor(self.row),
            gap: floor(self.gap),
            title_gap: floor(self.title_gap),
            top: floor(self.top),
            bottom: floor(self.bottom),
            chart: self.chart.map(floor),
            big_speed: self.big_speed,
        }
    }

    pub fn row(&self) -> Rems {
        s(self.row)
    }
}

#[cfg(test)]
mod tests {
    use super::Density;

    #[test]
    fn everything_fits_from_the_smallest_height_up() {
        for (session_speed, limit) in [(false, 700.), (true, 800.)] {
            let smallest = Density::at(0., false).window_height(session_speed);
            assert!(smallest < limit, "{smallest}");
            for height in (smallest.ceil() as i32)..1600 {
                let density = Density::for_height(height as f32, session_speed);
                assert!(density.window_height(session_speed) <= height as f32 + 0.01, "{height}: {density:?}");
            }
        }
    }

    #[test]
    fn big_speed_needs_a_tall_window() {
        let card = |height: f32| Density::for_height(height, false).chart_card(height, false);
        assert!(card(900.) < super::BIG_SPEED);
        assert!(card(1100.) > super::BIG_SPEED);
        assert!((card(1200.) - card(1100.) - 100.).abs() < 0.01);
    }

    #[test]
    fn chart_is_shown_in_the_default_window() {
        assert!(Density::for_height(900., false).chart.is_some());
        assert!(Density::for_height(900., true).chart.is_some());
        assert!(Density::for_height(800., true).chart.is_none());
        assert_eq!(Density::for_height(1400., true), Density::at(1., true));
    }
}
