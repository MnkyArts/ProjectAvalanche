pub const TITLE_UPDATE_1_02: u32 = 0x0102;
pub const TITLE_UPDATE_3_02: u32 = 0x0302;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Executable {
    pub title_update: Option<u32>,
}

impl Executable {
    pub const DISC: Self = Self { title_update: None };
    pub const TITLE_UPDATE_1_02: Self = Self { title_update: Some(TITLE_UPDATE_1_02) };
    pub const TITLE_UPDATE_3_02: Self = Self { title_update: Some(TITLE_UPDATE_3_02) };

    pub fn mounted() -> Self {
        Self { title_update: ssx_assets::data_roots::title_update_version() }
    }

    pub fn reverse_camera_swaps_dpad(self) -> bool {
        self.title_update.is_some()
    }

    pub fn classic_prewind_by_the_standard_filter(self) -> bool {
        self.title_update == Some(TITLE_UPDATE_3_02)
    }

    pub fn scales_the_classic_diagonal(self) -> bool {
        self.title_update == Some(TITLE_UPDATE_3_02)
    }

    pub fn scales_continuous_custom_awards_by_dt(self) -> bool {
        self.title_update == Some(TITLE_UPDATE_3_02)
    }

    pub fn standard_controls_before_the_start_under_the_reverse_camera(self) -> bool {
        self.title_update.is_some()
    }

    pub fn classic_controls(self, classic: bool, track_started: bool, reverse_camera: bool) -> bool {
        classic
            && !(self.standard_controls_before_the_start_under_the_reverse_camera() && !track_started && reverse_camera)
    }

    pub fn boarder_generic_sfx(self) -> bool {
        self.title_update == Some(TITLE_UPDATE_3_02)
    }

    pub fn clears_the_explore_board_at_the_results(self) -> bool {
        self.title_update == Some(TITLE_UPDATE_3_02)
    }

    pub fn runs_head_to_head(self) -> bool {
        self.title_update == Some(TITLE_UPDATE_3_02)
    }

    pub fn registers_game_update_time_stamp(self) -> bool {
        self.title_update == Some(TITLE_UPDATE_3_02)
    }

    pub fn books_global_event_earnings_at_the_withdraw(self) -> bool {
        self.title_update == Some(TITLE_UPDATE_3_02)
    }

    pub fn run_xp_by_run_bracket(self) -> bool {
        self.title_update == Some(TITLE_UPDATE_3_02)
    }

    pub fn notified_record_tint(self) -> u32 {
        if self.title_update == Some(TITLE_UPDATE_3_02) { 0xFF05_B8F3 } else { 0xFFFF_FFFF }
    }

    pub fn build_number(self) -> Option<u32> {
        match self.title_update {
            None => Some(DISC_BUILD),
            Some(TITLE_UPDATE_1_02) => Some(TITLE_UPDATE_1_02_BUILD),
            Some(TITLE_UPDATE_3_02) => Some(TITLE_UPDATE_3_02_BUILD),
            Some(_) => None,
        }
    }
}

pub const DISC_BUILD: u32 = ssx_formats::ghost::RECORDER_BUILD;
pub const TITLE_UPDATE_1_02_BUILD: u32 = 0x6DB6A;
pub const TITLE_UPDATE_3_02_BUILD: u32 = 0x6E1B2;

pub const CLASSIC_DIAGONAL_THRESHOLD: f32 = 0.95;
pub const CLASSIC_DIAGONAL_SCALE: f32 = 0.7;
pub const CONTINUOUS_CUSTOM_AWARD_SCALE: f32 = 0.5;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_update_switches_its_own_changes() {
        let d = Executable::DISC;
        let (one, three) = (Executable::TITLE_UPDATE_1_02, Executable::TITLE_UPDATE_3_02);
        assert_eq!(d, Executable::default());
        let switches = |e: Executable| {
            (
                e.reverse_camera_swaps_dpad(),
                e.classic_prewind_by_the_standard_filter(),
                e.scales_the_classic_diagonal(),
                e.scales_continuous_custom_awards_by_dt(),
                e.boarder_generic_sfx(),
                e.clears_the_explore_board_at_the_results(),
            )
        };
        assert_eq!(switches(d), (false, false, false, false, false, false));
        assert_eq!(switches(one), (true, false, false, false, false, false));
        assert_eq!(switches(three), (true, true, true, true, true, true));
        assert_eq!(CLASSIC_DIAGONAL_THRESHOLD.to_bits(), 0x3F73_3333);
        assert_eq!(CLASSIC_DIAGONAL_SCALE.to_bits(), 0x3F33_3333);
        assert_eq!(CONTINUOUS_CUSTOM_AWARD_SCALE.to_bits(), 0x3F00_0000);
        assert_eq!([d, one, three].map(Executable::build_number), [Some(449_053), Some(449_386), Some(450_994)]);
        for exe in [d, one, three] {
            let update = exe != d;
            assert_eq!(exe.standard_controls_before_the_start_under_the_reverse_camera(), update);
            assert_eq!(exe.classic_controls(true, false, true), !update);
            assert!(exe.classic_controls(true, true, true) && exe.classic_controls(true, false, false));
            assert!(!exe.classic_controls(false, false, true) && !exe.classic_controls(false, true, false));
        }
        assert_eq!(Executable { title_update: Some(0x0402) }.build_number(), None);
    }
}
