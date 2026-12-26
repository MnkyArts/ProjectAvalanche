use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, FRAC_PI_4, FRAC_PI_6, PI};

use glam::Vec3;

use crate::air::{AerialTuning, AerialVariant};
use crate::character::{
    BallisticTuning, CarvingTuning, CharacterProperties, PidGains, PlayerTuning, QueryTuning,
    ResolvedCharacterProperties, Tuning,
};
use crate::collision::CollisionWorld;
use crate::curve::Curve;
use crate::janked::JankedTuning;
use crate::landing::BalanceTuning;
use crate::rider::World;
use crate::scoring::ScoringTuning;
use crate::surface::{SurfaceProperties, SurfaceTable};
use crate::tricks::TrickTuning;

fn snow() -> SurfaceProperties {
    SurfaceProperties {
        adhesion_accel: -0.0125,
        adhesion_accel_ice_axe_low: -0.0125,
        adhesion_accel_ice_axe_high: -0.0125,
        adhesion_dist_above: 0.9,
        adhesion_dist_below: 0.12,
        dig_lean: 5.6,
        dig_lean_ice_axe_low: 5.6,
        dig_lean_ice_axe_high: 5.6,
        friction: 0.03,
        friction_brake: 0.7,
        friction_uber_bail: 0.7,
        friction_ice_axe_low: 0.03,
        friction_ice_axe_high: 0.03,
        friction_brake_ice_axe_low: 0.7,
        friction_brake_ice_axe_high: 0.7,
        snow_depth: 0.15,
        riding_depth: 0.05,
        board_chatter_height: 0.0,
        surface_rumble_value: 0.0,
    }
}

pub const AIR_CP_MAX: [(&str, f32); 25] = [
    ("FlipActuatorStrength", 0.015),
    ("FlipMaxVelocity", 6.0),
    ("FlipMaxPrewindVelocity", 13.0),
    ("FlipMaxLaunchVelocity", 13.0),
    ("SpinActuatorStrength", 0.015),
    ("SpinMaxVelocity", 6.0),
    ("SpinMaxPrewindVelocity", 15.0),
    ("SpinMaxLaunchVelocity", 15.0),
    ("FlipMinAssistFactor", 0.8),
    ("FlipMaxAssistFactor", 1.0),
    ("SpinMinAssistFactor", 0.8),
    ("SpinMaxAssistFactor", 1.0),
    ("PrewindAccumRate", 0.1),
    ("AwesomePrewindAccumRate", 0.2),
    ("PrewindDecayRateNatural", 0.0),
    ("AwesomePrewindDecayRateNatural", 0.0),
    ("PrewindDecayRateReverse", 0.2),
    ("BoostMeterIncreaseModifier", 1.0),
    ("AwesomeBoostMeterIncreaseModifier", 1.0),
    ("SuperAwesomeBoostMeterIncreaseModifier", 1.0),
    ("TrickyTimerModifier", 1.0),
    ("TrickPointBonus", 1.03),
    ("BoostBonus", 1.5),
    ("TrickyBonus", 1.25),
    ("MaxRewindCount", 3.0),
];

pub fn tuning() -> Tuning {
    let cp = |pairs: &[(&str, f32)]| CharacterProperties {
        name: "test".into(),
        floats: pairs.iter().chain(AIR_CP_MAX.iter()).map(|(k, v)| (k.to_string(), *v)).collect(),
    };
    let max = cp(&[
        ("BoostAccelLow", 0.0),
        ("AwesomeBoostAccelLow", 0.0),
        ("BoostAccelHigh", 30.0),
        ("AwesomeBoostAccelHigh", 33.0),
        ("BoostDrainRate", 18.0),
        ("AwesomeBoostDrainRate", 0.0),
        ("MaxBoostSpeed", 205.0),
        ("AwesomeMaxBoostSpeed", 229.0),
        ("UnstuckAssistAccelLow", 0.0),
        ("UnstuckAssistAccelHigh", 27.0),
        ("MaxUnstuckAssistSpeed", 97.0),
        ("HorizontalTerminalVelocity_Ground", 200.0),
        ("HorizontalTerminalVelocity_Air", 120.0),
        ("VerticalTerminalVelocity_Ground", 220.0),
        ("VerticalTerminalVelocity_Air", 250.0),
        ("TuckedVelocityMultiplier", 1.15),
        ("GravityAcceleration_Ground", -22.0),
        ("GravityAcceleration_Air", -24.0),
        ("GravityAcceleration_Wingsuit", -6.0),
        ("HorizontalTerminalVelocity_Wingsuit", 275.0),
        ("VerticalTerminalVelocity_Wingsuit", 250.0),
        ("HorizontalTerminalVelocityFalloffTime_Wingsuit", 320.0),
        ("VerticalTerminalVelocityFalloffTime_Wingsuit", 300.0),
        ("GravityAccelerationMultiplierTime_Wingsuit", 300.0),
        ("WingsuitDurabilityModifier", 3.0),
        ("IceAxeDigModifier", 1.0),
        ("PhysicalDamageModifier", 0.15),
        ("HealthRegenModifier", 3.0),
        ("IceAxeDurabilityModifier", 5.0),
        ("TemperatureLossModifier", 0.2),
        ("TemperatureGainModifier", 5.0),
        ("OxygenLossThresholdModifier", 1.0),
        ("OxygenGainThresholdModifier", 1.0),
        ("OxygenTankUsageModifier", 0.4),
        ("GainFromTankRateModifier", 1.15),
        ("HeadLampBatteryModifier", 2.9),
        ("PulseGogglesBatteryModifier", 3.0),
    ]);
    let carving = CarvingTuning {
        friction_force_multiplier: 0.015,
        normal_force_multiplier: 3.0,
        vertical_surface_angle_threshold: std::f32::consts::FRAC_PI_3,
        collision_radius_base: 0.13,
        collision_radius_upright_offset: 0.25,
        height_to_allow_full_unstuck_assist: 5.0,
        height_to_allow_partial_unstuck_assist: 10.0,
        height_to_allow_full_boost: 20.0,
        height_to_allow_partial_boost: 20.0,
        height_considered_uphill: 10.0,
        on_ground_distance_threshold: -0.1,
        max_lean_vel: 0.087_266_46,
        max_lean_accel: 0.05,
        max_lean_angle: 1.221_730_5,
        max_lean_input: 0.928_571_4,
        equilibrium_lean_angle: 1.134_464,
        max_spin_vel: 0.110_537_52,
        max_spin_accel: 0.32,
        max_spin_angle: 2.094_395_2,
        max_spin_input: 0.458_333_34,
        max_pitch_vel: 0.157_079_64,
        max_pitch_accel: 0.09,
        max_pitch_angle: 1.134_464,
        lean_pid: PidGains { p: 0.7, i: 0.0025, d: 5.0 },
        spin_pid: PidGains { p: 1.5, i: 0.0, d: 1.0 },
        pitch_pid: PidGains { p: 0.8, i: 0.01, d: 4.0 },
        early_slip_input_limit: 2.792_526_7,
        early_slip_max_angle: 0.698_131_7,
        slip_edge_hold_threshold: -0.75,
        speed_threshold: 0.01,
        goofy_hysteresis_angle: 0.0,
        stopped_threshold: 0.01,
        riding_height_neutral: -0.83,
        stop_speed_threshold: 0.023_166_666,
        stop_accel_threshold: 0.001_111_111_1,
        min_stick_magnitude_for_go: 0.5,
        min_landing_impact_velocity: 0.02,
        slip_friction_input_curve: Curve::new(vec![
            [0.0, 0.0],
            [1.570_794_7, 0.0],
            [2.781_497_5, 0.271_966_34],
            [2.892_077, 1.0],
            [std::f32::consts::PI, 1.0],
        ]),
        landing_velocity_decay_curve: Curve::new(vec![[0.0, 0.543_933], [60.0, 0.970_711_2]]),
        lean_input_curve: Curve::new(vec![
            [0.0, 0.0],
            [0.087_921_84, 0.532_544_2],
            [0.143_872_1, 0.739_644_77],
            [0.221_136_75, 0.849_112_3],
            [0.341_918_26, 0.905_325_3],
            [0.482_237_96, 0.937_869_67],
            [1.0, 1.0],
        ]),
        max_lean_vs_speed_curve: Curve::new(vec![
            [0.0, 0.174_532_77],
            [0.151_324_08, 0.174_532_77],
            [0.275_376_62, 0.773_207_1],
            [0.534_879_5, 1.036_056],
            [0.652_493, 1.378_623],
            [0.833_782_7, 1.537_373_5],
            [0.925_925_9, 1.570_794_9],
        ]),
        lean_input_angle_transform: Curve::new(vec![
            [-PI, -PI],
            [-2.403_291_2, -1.706_629_2],
            [-1.570_794_9, -1.570_794_9],
            [1.570_794_9, 1.570_794_9],
            [2.388_015_3, 1.706_628_2],
            [PI, PI],
        ]),
        wiggle_offset_angle_curve: Curve::new(vec![[-1.0, 30.0], [-0.5, 25.0], [0.5, -25.0], [1.0, -30.0]]),
        pitch_vs_normal_curve: Curve::new(vec![[0.0, 0.2], [0.004, 0.65], [0.008, 0.9], [0.011, 1.0], [0.015, 1.0]]),
        balance_surface_adhesion_modifier_curve: Curve::new(vec![[0.0, 1.0], [1.570_794_9, 0.0]]),
        bias: 1.0,
        bias_weight: 0.5,
        uphill_coefficient: 2.25,
        concavity_gain: 0.1,
        concavity_coefficient: 2.75,
        max_slip_angle_delta: 0.1,
        max_slip_dig_angle_delta: 0.0,
        riding_height_tucked: -0.73,
        riding_height_pre_jump: -0.6,
        riding_height_boost: -0.58,
        riding_height_min: 0.38,
        riding_height_max: 1.0,
        max_riding_height_delta: 0.1,
        riding_height_anim_blend_curve: Curve::new(vec![[0.0, 0.0], [8.0, 1.0]]),
        landing_riding_height_spring_stiffness_curve: Curve::new(vec![
            [0.0, 0.017_573_178],
            [9.999_998, 0.036_401_63],
            [17.864_075, 0.056_485_295],
            [27.378_635, 0.109_204_98],
            [41.845, 0.2],
            [65.533_966, 0.235_983_22],
            [120.0, 0.249_790_76],
        ]),
        landing_absorption_threshold: -0.01,
        min_landing_impact_velocity_ticks: 8.0,
        pitch_balance_stable_threshold: 0.1,
        snow_compression_restore_curve: Curve::new(vec![[0.0, 0.0], [25.809_057, 0.284_518_72], [100.0, 1.0]]),
        snow_compression_from_dig_curve: Curve::new(vec![[0.0, 0.05], [0.008, 0.05], [0.02, 0.05]]),
        prewind_carve_input_dampening_curve: Curve::new(vec![[0.0, 1.0], [1.0, 0.498_891_17]]),
        prewind_carve_input_classic_dampening_curve: Curve::new(vec![[0.0, 1.0], [1.0, 0.25]]),
        prewind_dampens_carving: true,
        board_press_friction_modifier: 0.1,
        collision_look_ahead: 16.0,
        collision_scan_forward_angle: 0.261_799_4,
        collision_scan_side_angle: 0.610_865_2,
        collision_steering_angular_vel: 0.011_623_893,
        scoring_vertical_surface_angle_threshold: 90.0,
        uber_crash_ticks_to_full_friction: 30.0,
        stance_angle_sideways_value: std::f32::consts::FRAC_PI_2,
        uber_crash_traj_angle_max_delta: 0.1,
        carving_spray_filter_responsiveness: 0.2,
        ice_axe: crate::ice_axe::IceAxeTuning::default(),
        surface_rumble: [0, 1].map(|_| {
            Curve::new(vec![
                [0.0, 0.0],
                [0.124_355_7, 0.025_104_5],
                [0.392_544_6, 0.359_832_5],
                [0.557_353_3, 1.0],
                [0.706_430_4, 1.0],
                [0.836_03, 1.0],
                [0.925_925_9, 1.0],
            ])
        }),
    };
    let queries = QueryTuning {
        cos_surface_is_horizontal_angle_threshold: 0.707_106_77,
        ballistic_probe_lookahead_ticks: 3.0,
        ballistic_probe_ray_radius: 0.4,
        fat_probe_ray_radius: 0.25,
        coefficient_of_restitution: 0.1,
        coefficient_of_friction: 0.1,
        min_bounce_speed: 0.008_333_334,
        max_ghost_bounce_speed: 0.05,
        jump_launch_speed_vs_speed: Curve::new(vec![[0.0, 0.15], [0.462_962_96, 0.2], [0.925_925_9, 0.22]]),
        jump_launch_angle_vs_speed: Curve::new(vec![
            [0.0, 0.0],
            [0.092_592_6, 0.017_453_277],
            [0.243_055_55, 0.069_813_11],
            [0.370_370_4, 0.139_626_22],
            [0.462_962_96, 0.174_532_77],
            [0.578_703_7, 0.191_986_05],
            [0.925_925_9, 0.209_439_34],
        ]),
        jump_launch_compression_factor: 0.25,
        jump_launch_forward_factor: 0.3,
        jump_launch_cos_small_angle: 0.990_268_05,
        up_bias_vs_ground_normal_angle: Curve::new(vec![[0.0, 0.0], [FRAC_PI_2, 0.15], [PI, 0.0]]),
        normal_bias_vs_lean_angle: Curve::new(vec![[0.0, 0.0], [FRAC_PI_4, 0.0], [FRAC_PI_2, 0.3], [PI, 0.3]]),
        num_jump_launch_probe_rays: 5,
        jump_launch_lookahead_ticks: 22.0,
        jump_launch_max_up_angle: 0.244_346_1,
        jump_launch_max_down_angle: 0.139_626_34,
        jump_launch_max_side_angle: 0.209_439_52,
        jump_launch_max_lateral_angle: 0.139_626_34,
        jump_launch_forward_factor_bonking: 0.6,
        correction_offset: 0.05,
        collision_probe_lookahead: 0.5,
        probe_ray_separation: Curve::new(vec![[0.0, 0.0], [0.25, 0.4], [0.5, 0.4]]),
        soft_ray_acceleration: Curve::new(vec![[0.0, 0.0], [0.25, 0.03], [0.5, 0.04], [1.0, 0.05]]),
        energy_preservation: Curve::new(vec![
            [0.0, 0.05],
            [0.436_332_32, 0.05],
            [FRAC_PI_2, 0.45],
            [2.705_260_3, 0.05],
            [PI, 0.05],
        ]),
        cos_angle_from_upright_for_no_impact_on_landing: 0.866_025_4,
        min_impact_speed_threshold: 0.075,
        max_impact_speed_threshold: 0.4,
        cos_angle_from_upright_for_impact_on_landing: -4.371_139e-8,
        landing_rumble: crate::rider::LandingRumbleTuning {
            min_speed: 0.2,
            max_speed: 1.0,
            min_weight: 0.4,
            max_weight: 0.7,
            min_time: 15.0,
            max_time: 30.0,
            time_curve: Curve::new(vec![[0.0, 0.0], [0.1, 1.0], [0.8, 0.5], [1.0, 0.0]]),
        },
    };
    Tuning {
        cp_min: max.clone(),
        cp_max: max,
        carving,
        ballistic: BallisticTuning {
            cos_angle_from_vertical: 0.866,
            cos_parallel_angle: 0.998_63,
            min_speed: 0.016_667,
        },
        queries,
        player: PlayerTuning {
            min_on_ground_jump_ticks: 10.0,
            max_in_air_jump_ticks: 8.0,
            filter_gain: 0.11,
            force_race_end_max_time: 3.0,
            stopped_speed_threshold: 0.01,
            out_of_bounds: crate::rider::boundary::BoundaryTuning {
                time_pow: 2.0,
                direction_pow: 2.0,
                strength_max: 1.0,
                timer_max: 0.5,
            },
        },
        janked: JankedTuning {
            in_soft_collision_ticks: 45.0,
            in_collision_ticks: 6.0,
            out_of_collision_ticks: 4.0,
            test_pos_update_factor: 0.1,
            distance_threshold: 1.0,
            hard_ray_radius: 0.05,
            soft_ray_radius: 0.3,
            anim_complete_tick: 59.0,
        },
        surfaces: SurfaceTable { records: [snow(); 12], chatter: [Default::default(); 12] },
        aerial: aerial(),
        balance: balance(),
        tricks: TrickTuning {
            tweak_switch_threshold: FRAC_PI_4,
            virtual_stick_persist_time: 15.0,
            added: Default::default(),
        },
        added_trick_ids: Default::default(),
        scoring: ScoringTuning {
            max_boost: 150.0,
            points_per_boost: 100.0,
            boost_wipeout_multiplier: 0.5,
            boost_percent_after_awesome: 0.25,
            awesome_time: 840.0,
            super_awesome_time: 840.0,
            unlimited_boost_while_awesome: true,
            super_awesome_points_activation: 10_000.0,
            rewind_bank_reset: 0.0,
            continuous_custom_awards_by_dt: false,
        },
        combo_flow: crate::scoring::ComboFlowTuning::default(),
        root_motion: crate::rootmotion::RootMotion::default(),
        grind: grind_tuning(),
        grind_steering: crate::rider::grind::steering::SteeringTuning::default(),
        board_press: crate::press::BoardPressTuning::data(),
        wingsuit: wingsuit(),
        survival: survival(),
        trip: trip(),
        avalanche: avalanche(),
        board_particle: crate::rider::board_particle::BoardParticleTuning::data(),
        posted_events: Default::default(),
        executable: crate::executable::Executable::DISC,
    }
}

pub fn avalanche() -> crate::avalanche::AvalancheTuning {
    let c = |p: &[[f32; 2]]| Curve::new(p.to_vec());
    let props = crate::avalanche::CarvingAvalancheTuning {
        friction_modifier: c(&[[0.0, 1.0], [0.277_952_5, 1.0], [3.5, 0.0]]),
        friction_ramp_up: c(&[[0.0, 0.0], [63.058_24, 0.121_338_844], [79.514_54, 0.422_594_07], [90.0, 1.0]]),
        drag_modifier: c(&[
            [0.0, 1.0],
            [0.903_317, 1.0],
            [1.373_381_7, 58.991_62],
            [1.721_682_5, 87.987_434],
            [2.027_507_5, 100.0],
            [3.5, 100.0],
        ]),
        wind_modifier: c(&[[0.0, 0.0], [2.792_070_6, 0.401_673_56], [7.0, 0.389_121_23]]),
        tumble_enter: 4.0,
        tumble_exit: 2.0,
        effect_ramp_up: c(&[
            [0.0, 0.0],
            [9.830_256, 0.164_020_96],
            [20.856_085, 0.513_227_34],
            [30.088_556, 1.0],
            [90.0, 1.0],
        ]),
        tumble_start_ramp_up_threshold: 0.9,
        min_air_time_for_ramp_up: 20.0,
        damage: c(&[[0.0, 0.0], [0.650_887_4, 0.0], [2.810_65, 0.202_380_78], [4.201_182_4, 0.690_476_06], [7.0, 1.0]]),
        damage_multiplier: 0.0025,
        wind_decay: c(&[[0.0, 1.0], [59.999_99, 1.0], [120.194_15, 1.595_237_9], [240.0, 2.0]]),
        tumble_exit_decay: c(&[
            [0.0, 2.0],
            [35.786_057, 8.447_889],
            [103.273_895, 18.691_792],
            [180.970_84, 30.0],
            [240.0, 30.0],
        ]),
        delay_reentry: 60.0,
        reentry_multiplier: c(&[[0.0, 10.0], [75.4619, 4.093_125_3], [127.585_075, 2.496_673], [240.0, 1.0]]),
        tumble_damage_multiplier: 2.0,
        rumble: [0, 1].map(|_| {
            c(&[
                [0.0, 0.0],
                [0.478_559_8, 0.037_656_8],
                [1.914_239_2, 0.196_652_7],
                [2.936_488_2, 0.514_644_3],
                [3.5, 1.0],
            ])
        }),
    };
    crate::avalanche::AvalancheTuning {
        surface_epsilon: 0.01,
        culling_distance: 80.0,
        board_half_length: 0.6,
        aggregate_gain: 0.346_573_6,
        probe_gain: 0.346_573_6,
        carving_sets: [props.clone(), props.clone(), props],
        ..Default::default()
    }
}

pub fn trip() -> crate::trip::TripTuning {
    crate::trip::TripTuning {
        short_look_ahead: 2.5,
        long_look_ahead: 7.0,
        min_traj_height: 0.16,
        max_traj_height: 1.26,
        min_obstacle_height: 0.48,
        max_obstacle_height: 1.8,
        min_obstacle_grade: 2.0,
        energy_preservation: 0.75,
        min_obstacle_clearance: 0.6,
        min_speed: 0.233_333_33,
        max_damage_speed: 0.6,
        damage_amount: 0.3,
    }
}

pub fn aerial() -> AerialTuning {
    let one = || Curve::new(vec![[0.0, 1.0], [60.0, 1.0]]);
    AerialTuning {
        input_x_dead_zone_time: 60.0,
        input_y_dead_zone_time: 20.0,
        auto_upright_time: 40.0,
        flip_wiggle_responsiveness: 0.1,
        spin_wiggle_responsiveness: 0.075,
        roll_max_velocity: 0.069_813_17,
        roll_max_prewind_velocity: 0.104_719_76,
        roll_threshold_angle: FRAC_PI_4,
        roll_threshold_velocity_scale: 6.0,
        wobble_max_velocity: 0.026_179_94,
        wobble_adjustment_ratio: 0.25,
        flip_max_assist_velocity: 0.314_159_27,
        flip_assist_curve: Curve::new(vec![[0.0, 1.0], [30.0, 1.0], [48.0, 0.0], [60.0, 0.0]]),
        flip_forward_balance_compensation_time: 6.0,
        flip_backward_balance_compensation_time: 2.0,
        flip_bias_velocity: 0.0,
        flip_idle_speed_percentage: 0.1,
        flip_idle_time_threshold: 6.0,
        swivel_brake_tolerance: FRAC_PI_4,
        swivel_convergence: 0.05,
        spin_max_assist_velocity: 0.314_159_27,
        spin_assist_curve: one(),
        spin_balance_compensation_time: 2.0,
        spin_idle_speed_percentage: 0.1,
        spin_idle_time_threshold: 6.0,
        airborne: AerialVariant {
            takeoff_flip_strength: Some(Curve::new(vec![[0.0, 0.0], [60.0, 0.0], [120.0, 1.0]])),
            takeoff_spin_strength: Some(one()),
            enable_air_jumps: true,
            enable_prewind_by_default: false,
        },
        jump: AerialVariant {
            takeoff_flip_strength: None,
            takeoff_spin_strength: None,
            enable_air_jumps: false,
            enable_prewind_by_default: true,
        },
    }
}

pub fn balance() -> BalanceTuning {
    let c = |p: &[[f32; 2]]| Curve::new(p.to_vec());
    let recover_hindering =
        c(&[[0.0, 0.001_046_022_4], [0.612_279, 0.002_172_946], [1.200_372_3, 0.005_011_084], [1.570_794_9, 0.01]]);
    let restore = c(&[
        [0.0, 0.059_414_215],
        [0.269_424_32, 0.035_983_25],
        [0.785_397_35, 0.014_225_93],
        [1.181_908_5, 0.005_439_318_7],
        [1.570_794_9, 0.000_125_520_86],
    ]);
    BalanceTuning {
        bail_angle_curve: c(&[
            [0.0, 1.047_196_6],
            [0.931_784_3, 0.693_100_04],
            [2.169_071_7, 0.696_583],
            [PI, 1.047_196_6],
        ]),
        bail_tumble_angular_velocity_curve: c(&[
            [0.0, 0.032_131_51],
            [0.537_875_95, 0.124_144_614],
            [0.925_925_9, 0.214_697_18],
        ]),
        recovery: c(&[
            [0.0, 0.000_144_227_41],
            [0.398_426_86, 0.001_529_930_2],
            [0.847_770_9, 0.004_722_835_5],
            [1.570_794_9, 0.01],
        ]),
        restore: restore.clone(),
        recovery_helping: c(&[[0.0, 0.000_920_499_7], [0.902_506_9, 0.004_212_857_7], [1.570_794_9, 0.01]]),
        restore_helping: c(&[
            [0.0, 0.064_615_354],
            [0.268_153_46, 0.050_769_206],
            [0.789_209_9, 0.043_076_9],
            [1.183_179_4, 0.042_307_667],
            [1.573_336_6, 0.041_666_646],
            [1.845_302_6, 0.016_666_643],
            [2.122_352_1, 0.009_057_946_5],
            [PI, 0.0],
        ]),
        recovery_hindering: recover_hindering,
        restore_hindering: restore,
        impact_stiffness_multiplier: 0.75,
        spin_spring_stiffness: 0.012,
        impact_spin_spring_stiffness: 0.003,
        back_slide_threshold: 1.396_263_4,
        input_dead_zone: 0.2,
        stabilized_spin_vel: 0.017_453_292,
        stabilized_spin_angle: 25.0,
        stabilized_pitch_vel: 60.0,
        stabilized_pitch_angle: 0.436_332_32,
        pitch_balance_stable_threshold: 0.1,
        max_ticks_in_auto_backslide: 45.0,
        max_ticks_since_sig_trick_held_for_uber_bail: 16.0,
        uber_crash_ticks_to_full_friction: 30.0,
        max_pitch_angle_vel_to_prevent_braking: 0.02,
        min_landing_impact_velocity_ticks: 8.0,
        allow_bails: false,
        tumble_friction_curve: c(&[
            [-PI, 0.583_569_05],
            [-1.255_619_4, 0.362_605_8],
            [-1.047_197_1, 0.0],
            [1.047_195_8, 0.0],
            [1.265_785_6, 0.385_268_7],
            [PI, 0.577_903_3],
        ]),
        spin_impact: c(&[[0.0, 0.0], [0.05, 0.0], [0.15, 0.046_542_07], [0.3, 0.127_990_7], [0.5, 0.127_990_7]]),
        pitch_impact: c(&[[0.0, 0.0], [0.025, 0.0], [0.35, 0.0], [0.5, 0.0]]),
    }
}

pub fn plane(half: f32, slope: f32) -> CollisionWorld {
    let (s, c) = slope.sin_cos();
    let p = |x: f32, z: f32| Vec3::new(x, -z * s, z * c);
    let v = [p(-half, -half), p(-half, half), p(half, half), p(half, -half)];
    let mut w = CollisionWorld::default();
    w.push_cluster(&v, None, None, &[[0, 1, 2], [0, 2, 3]], 0, 0);
    w.finish();
    w
}

pub fn add_quad(w: &mut CollisionWorld, corners: [Vec3; 4], class: u8) {
    w.push_cluster(&corners, None, None, &[[0, 1, 2], [0, 2, 3]], 0, class);
}

pub fn add_floor(w: &mut CollisionWorld, x: [f32; 2], z: [f32; 2], y: f32, class: u8) {
    let p = |x: f32, z: f32| Vec3::new(x, y, z);
    add_quad(w, [p(x[0], z[0]), p(x[0], z[1]), p(x[1], z[1]), p(x[1], z[0])], class);
}

pub fn world(collision: CollisionWorld) -> World {
    let tuning = tuning();
    let props = ResolvedCharacterProperties::resolve(&tuning.cp_max).expect("complete test properties");
    World {
        collision,
        tuning,
        props,
        starts: Vec::new(),
        triggers: crate::triggers::TriggerSet::default(),
        events: Vec::new(),
        end_locator: None,
        survival: crate::survival::DropSurvival::default(),
        switches: ssx_assets::career::switches::RuleSwitches::OFF,
    }
}

pub fn grind_tuning() -> crate::rider::grind::GrindTuning {
    use crate::rider::grind::{GrindProperties, GrindTuning};
    let regular = GrindProperties {
        max_active_angular_vel_on_entry: FRAC_PI_4,
        max_active_angular_vel_steady_state: 0.104_719_76,
        max_approach_angular_vel: 0.043_633_23,
        max_approach_angular_vel_gentle: 0.034_906_585,
        max_joystick_exit_angle: 0.261_799_4,
        max_approach_angle: FRAC_PI_4,
        max_tail_angle: FRAC_PI_3,
        max_path_angle: FRAC_PI_4,
        max_path_height_fall: 0.3,
        max_path_height_rise: 0.8,
        min_ridgiprocity_active: 0.2,
        min_ridgiprocity_start: 0.25,
        min_speed_threshold_active: 0.069_444_45,
        min_speed_threshold_start: 0.138_888_9,
        min_target_speed: 0.0,
        min_target_speed_gain: 0.2,
    };
    let super_ = GrindProperties {
        max_active_angular_vel_steady_state: 0.261_799_4,
        max_path_height_fall: 1.2,
        max_path_height_rise: 1.2,
        min_speed_threshold_active: 0.004_629_63,
        min_speed_threshold_start: 0.023_148_15,
        min_target_speed: 0.370_370_4,
        ..regular.clone()
    };
    let thrust = vec![
        [0.0, 0.010_147_926],
        [0.043_648_35, 0.010_147_926],
        [0.092_678, 0.009_906_309],
        [0.157_047_23, 0.010_080_065],
        [0.218_500_5, 0.009_959_345],
        [0.277_327_54, 0.009_657_547],
        [0.351_724_24, 0.009_235_028],
        [0.451_332_57, 0.008_631_431],
        [0.545_200_77, 0.007_907_115],
        [0.626_913_3, 0.005_372_007],
        [0.694_444_5, 0.000_272_222_2],
    ];
    GrindTuning {
        regular,
        super_,
        input_dead_zone_angle: FRAC_PI_6,
        spin_velocity_gain: 0.1,
        spin_angle_gain: 0.1,
        blend_value_gain: 0.1,
        press_stiffness: 0.03,
        normal_decay_gain: 0.2,
        veering_angle_stiffness: 0.005,
        thrust_curve: Curve::new(thrust),
        max_lean_input_curve: Curve::new(vec![[0.0, 0.087_266_39], [0.925_925_9, 0.087_266_39]]),
        wind_modifier: 4.0,
    }
}

pub fn wingsuit() -> crate::wingsuit::WingsuitTuning {
    use crate::character::PidGains;
    let c = |p: &[[f32; 2]]| Curve::new(p.to_vec());
    let input = c(&[[0.0, 0.0], [0.4, 0.2], [0.8, 0.6], [1.0, 1.0]]);
    let pid = PidGains { p: 0.3, i: 0.0, d: 10.0 };
    crate::wingsuit::WingsuitTuning {
        roll_pid: pid,
        roll_input: input.clone(),
        max_roll_vel: 0.104_719_76,
        max_roll_accel: 0.15,
        max_roll_angle: PI,
        max_roll_input: 0.5,
        pitch_pid: pid,
        pitch_input: input.clone(),
        pitch_vs_speed: None,
        max_pitch_vel: 0.157_079_64,
        max_pitch_accel: 0.15,
        max_pitch_angle: 2.879_793_2,
        max_pitch_input: 0.151_515_16,
        roll_to_turn: c(&[
            [-1.0, 0.352_941],
            [-0.801_379_4, 0.399_433_26],
            [-0.601_364_14, 0.696_883_7],
            [-0.401_379_4, 0.892_351_1],
            [-0.278_620_84, 0.750_708_04],
            [-0.194_482_92, 0.393_767_54],
            [-0.082_758_784, 0.099_15],
            [-0.001_379_49, 0.0],
            [0.074_482_56, 0.096_317_17],
            [0.198_620_44, 0.393_767_54],
            [0.286_896_35, 0.750_708_04],
            [0.401_363_85, 0.900_849_64],
            [0.601_379_04, 0.696_883_7],
            [0.799_999_7, 0.405_098_97],
            [1.0, 0.352_941],
        ]),
        max_roll_to_lift_coefficient: 0.05,
        max_roll_to_lift: 0.005,
        roll_to_turn_time: c(&[
            [0.0, 0.0],
            [18.951_717, 0.079_320_01],
            [27.062_061, 0.184_135_85],
            [101.296_58, 0.999_999_8],
            [200.0, 1.0],
        ]),
        yaw_pid: pid,
        yaw_input: input,
        max_yaw_vel: 0.104_719_76,
        max_yaw_accel: 0.15,
        max_yaw_angle: PI,
        max_yaw_input: 0.166_666_67,
        lift: c(&[
            [-0.111_111_11, -0.15],
            [-0.027_777_778, 0.0],
            [0.027_777_778, 0.6],
            [0.055_555_556, 0.85],
            [0.127_777_79, 0.85],
            [0.222_222_22, 0.0],
            [0.277_777_8, 0.0],
        ]),
        max_lift_coefficient: 0.035,
        lift_time: c(&[[0.0, 0.0], [91.034_46, 0.0], [119.724_13, 1.0], [200.0, 1.0]]),
        cos_parallel_angle: 0.998_629_5,
        min_speed: 0.016_666_668,
        horizontal_terminal: c(&[[0.0, 1.0], [0.581_037_16, 1.0], [0.954_619, 0.312_638_4], [1.0, 0.126_385_63]]),
        vertical_terminal: c(&[[0.0, 1.0], [0.699_351_6, 1.0], [0.963_533_1, 0.780_487_66], [1.0, 0.572_061_96]]),
        gravity: c(&[
            [0.0, 0.745_009_9],
            [0.399_513_72, 1.011_085],
            [0.601_296_5, 1.596_451_3],
            [0.742_301_34, 2.802_659_5],
            [0.854_132_8, 3.991_129_4],
            [0.949_756_74, 4.913_524],
            [1.0, 5.587_582],
        ]),
        maximum_y_velocity: 0.0,
        handle_decay_ticks: 8.0,
        base_damage_rate: 0.000_138_333_33,
        flow: wingsuit_flow(),
    }
}

pub fn wingsuit_flow() -> crate::wingsuit::WingsuitFlow {
    use crate::tags::TagWindow;
    use crate::wingsuit::{BlendCurve, FlowTransition, HandleTag};
    let tr =
        |time: f32, uber_trigger: Option<bool>| FlowTransition { blend: BlendCurve { time, curve: 0 }, uber_trigger };
    crate::wingsuit::WingsuitFlow {
        deploy_end: 17.0,
        retract_end: 20.0,
        airborne_to_enter: tr(8.0, Some(true)),
        jump_to_enter: tr(12.0, Some(true)),
        airborne_to_fly: tr(8.0, Some(true)),
        enter_to_fly: tr(30.0, None),
        fly_to_exit: tr(15.0, Some(false)),
        fly_to_exit_board_particle: tr(8.0, None),
        exit_to_airborne: tr(15.0, None),
        handle_deploy: HandleTag {
            window: TagWindow::new(4.0, 6.0, false),
            value: 1.0,
            mode: 3,
            reset: None,
            spline: vec![0.0, 0.137_995_81, 0.316_406_25, 0.5, 0.683_593_75, 0.862_004_16, 1.0],
        },
        handle_retract: HandleTag {
            window: TagWindow::new(10.0, 5.0, false),
            value: 0.0,
            mode: 3,
            reset: None,
            spline: vec![0.0, 0.172_361_37, 0.389_489_53, 0.610_510_47, 0.827_638_6, 1.0],
        },
        retract_rotation: None,
        ride: ride_takes(),
    }
}

pub fn ride_takes() -> crate::wingsuit::RideTakes {
    use crate::wingsuit::{BlendCurve, LandRoute, LandSignal as L, RideBlend};
    let bits = |s: &[L]| s.iter().fold(0, |m, l| m | l.bit());
    let route = |to_riding, early, requires: &[L], forbids: &[L], blend| LandRoute {
        to_riding,
        early,
        requires: bits(requires),
        forbids: bits(forbids),
        blend,
    };
    let (tsb, pivot) = (|time| RideBlend::TimeScale { time }, |time| RideBlend::Pivot { time });
    let default = RideBlend::Curve(BlendCurve { time: 8.0, curve: 0 });
    let (sa, vc, ut) = (L::StateAirborne, L::VeryClose, L::UberTrigger);
    crate::wingsuit::RideTakes {
        riding_to_jump: tsb(8.0),
        riding_to_get_going: default,
        riding_to_airborne: tsb(16.0),
        riding_to_airborne_board_particle: pivot(6.0),
        impact_bail: pivot(6.0),
        impact: tsb(6.0),
        uber_hop: pivot(0.0),
        land: vec![
            route(false, false, &[L::AttemptBonk, vc], &[], tsb(8.0)),
            route(true, false, &[sa, vc, ut], &[L::SignatureTrick], pivot(6.0)),
            route(true, false, &[sa, vc, ut, L::SignatureTrick], &[], default),
            route(true, false, &[sa, vc, L::BoardParticle], &[], pivot(6.0)),
            route(true, false, &[sa, vc, L::ImpactBail], &[], pivot(6.0)),
            route(true, true, &[vc, ut], &[], pivot(6.0)),
            route(true, false, &[sa, vc], &[], tsb(15.0)),
            route(true, true, &[vc], &[], tsb(15.0)),
        ],
    }
}

pub fn survival() -> crate::survival::SurvivalTuning {
    crate::survival::SurvivalTuning {
        vignette_health_stiffness: 0.0005,
        vignette_health_stiffness_damaged: 0.05,
        vignette_min_permanent_health: 0.5,
        instantaneous_damage_display_time: 22.5,
        instantaneous_damage_display_amount: 0.4,
        health_recovery_over_time_regular: 0.006_666_667,
        health_recovery_over_time_survival: 0.002,
        health_recovery_delay_regular: 6.0,
        health_recovery_delay_survival: 150.0,
        permanent_health_loss_percent: 0.25,
        impact_speed_gain: 0.75,
        impact_damage_threshold_low: 0.0,
        impact_damage_threshold_high: 0.5,
        impact_damage_step: 0.1,
        impact_damage_amount: 0.395,
        uber_bail_damage_amount: 0.4,
        min_ticks_between_impact_damage: 8.0,
        base_armour_damage_modifier: 1.0,
        ice_axe_damage_threshold: 0.0,
        base_ice_axe_damage_rate: 0.000_666_666_66,
        base_temperature_loss_rate: 0.002,
        base_temperature_gain_rate: 0.000_833_333_35,
        permanent_temperature_loss_percent: 0.1,
        vignette_min_permanent_temperature: 0.5,
        base_oxygen_loss_threshold: 10.0,
        base_oxygen_loss_rate: 0.02,
        base_oxygen_gain_threshold: 55.0,
        base_oxygen_gain_rate: 0.0105,
        permanent_oxygen_loss_percent: 0.0,
        oxygen_flow_worse_stiffness: 0.0002,
        oxygen_flow_better_stiffness: 0.006,
        base_oxygen_tank_usage_rate: 0.000_666_666_66,
        base_oxygen_gain_from_tank_rate: 0.003_333_333_4,
        base_head_lamp_battery_life: 18_000.0,
        base_pulse_goggles_battery_life: 12_000.0,
        per_lap_health_bonus: 0.1,
        per_lap_temperature_bonus: 0.1,
        per_lap_oxygen_bonus: 0.1,
        per_lap_oxygen_tank_bonus: 0.1,
        health_vignette: Curve::new(vec![[0.0, 0.0], [1.0, 1.0]]),
        death_vignette: Curve::new(vec![[0.0, 1.0], [1.0, 0.0]]),
        temperature_vignette: Curve::new(vec![[0.0, 0.0], [1.0, 1.0]]),
        oxygen_vignette: Curve::new(vec![[0.0, 0.0], [1.0, 1.0]]),
        points_to_health: Curve::new(vec![[0.0, 0.0], [4000.0, 0.048_336_983]]),
        points_to_health_awesome_multiplier: 2.0,
        riding_on_rock_curve: Curve::new(vec![[0.0, 0.0], [0.999_984_74, 1.0], [1.0, 1.0]]),
        riding_on_rock_threshold: 0.7,
        uber_crash_landed_recently_threshold: 10.0,
        min_air_time_to_bail_on_rock_landing: 20.0,
    }
}

pub fn held_nis(
    binding: &str,
    origin: crate::nis::SceneOrigin,
    variant: crate::nis::IntroVariant,
    ticks: i16,
) -> std::sync::Arc<crate::nis::IntroAssets> {
    use ssx_assets::nis::{Blend, Channel, ElementClock, IntroNis, NisActor, NisClip, NisScene, ROLE_CHARACTER1, Rig};
    use ssx_formats::ant_anim::{Animation, AnimationInfo, RawAnimation, Skeleton};
    let info = AnimationInfo {
        name: binding.into(),
        codec_type: 0,
        anim_id: 0,
        trim_offset: 0.0,
        end_frame: ticks as u16,
        additive: false,
        channel_to_dof: Default::default(),
    };
    let rest = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
    let raw = RawAnimation {
        info,
        key_times: vec![0, ticks],
        quat_count: 1,
        vec3_count: 1,
        float_count: 0,
        cycle: false,
        data: [rest, rest].concat(),
    };
    let clip = NisClip {
        name: binding.into(),
        num_ticks: f32::from(ticks),
        fps_scale: 1.0,
        delta_trajectory: false,
        anim: ssx_assets::anim_clip::ClipData::Disc(Box::new(Animation::Raw(raw))),
        channels: std::collections::HashMap::from([
            ("AITrajectory.q".to_string(), Channel::Quat(0)),
            ("AITrajectory.t".to_string(), Channel::Vec3(0)),
        ]),
    };
    let actor = NisActor {
        name: "Character1".into(),
        role: ROLE_CHARACTER1,
        length: clip.num_ticks,
        clip,
        offset: None,
        choices: Vec::new(),
        seed: None,
        chooser: None,
        sequences: Vec::new(),
        root: None,
        tags: Default::default(),
        clock: ElementClock::SEQUENCE,
        pieces: Vec::new(),
        layers: Vec::new(),
    };
    let scene = NisScene {
        node: binding.into(),
        sequence: binding.into(),
        looping: None,
        actors: vec![actor],
        node_tags: Default::default(),
        problems: Vec::new(),
        active_signals: Vec::new(),
        heli_movement: None,
    };
    let rig = |name: &str| Rig {
        name: name.into(),
        skeleton: Skeleton { name: name.into(), joints: Vec::new(), traj_joint: None },
        defaults: std::collections::HashMap::new(),
    };
    let nis = IntroNis {
        binding: binding.into(),
        controller: "SF_test".into(),
        ready: scene.clone(),
        jump: scene,
        transition_blend: Blend::default_transition(),
        entry_blend: Blend::default_transition(),
        camera_entry_blend: Blend::cut(),
        branch_out: None,
        bundles: Vec::new(),
        rider: rig("genchar_rig"),
        heli: rig("helicopter_rig"),
        camera: rig("camera_rig"),
        cabin: Vec::new(),
        requires_wingsuit: false,
        character_of_interest: false,
        ready_loop: false,
        jump_start: 0.0,
    };
    let choice = crate::nis::IntroChoice {
        script: "test.lua".into(),
        binding: binding.into(),
        origin,
        locator_alternate: None,
        variant,
        binds_ghost: false,
    };
    std::sync::Arc::new(crate::nis::IntroAssets {
        choice,
        nis,
        jump_clip: 0,
        jump_clips: vec![0],
        piece_clips: Vec::new(),
        event: "test".into(),
        heli: Err("none".into()),
        loaded: None,
    })
}
