//! Deterministic synthetic ECU log generator.
//!
//! ```text
//! cargo run -p gen-samples --release            # small samples into ./samples
//! cargo run -p gen-samples --release -- --large # also samples/large_1m.csv (1,000,000 rows)
//! ```
//!
//! The simulation is a simple drivetrain model: a driver alternates cruising,
//! WOT pulls through the gears, shifts and decel. Boost, AFR, timing, knock,
//! IAT, load and speed follow plausibly from RPM and throttle. It is not a
//! physical engine model, just realistic-looking data for viewing and
//! performance testing.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// xorshift64* — deterministic, dependency-free.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn f(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Approximately normal noise (sum of uniforms).
    fn noise(&mut self, sd: f64) -> f64 {
        (self.f() + self.f() + self.f() + self.f() - 2.0) * sd * 1.73
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Cruise,
    Pull,
    Shift,
    Decel,
    Idle,
}

const GEAR_RATIOS: [f64; 6] = [3.6, 2.2, 1.5, 1.15, 0.95, 0.8];
/// mph per rpm in 1st gear divided by ratio.
const MPH_PER_RPM_X_RATIO: f64 = 0.0365;

struct Sim {
    rng: Rng,
    t: f64,
    rpm: f64,
    gear: usize,
    tps: f64,
    boost: f64,
    iat: f64,
    ect: f64,
    knock: f64,
    phase: Phase,
    phase_left: f64,
    shift_from: usize,
}

struct Row {
    rpm: f64,
    boost: f64,
    boost_target: f64,
    afr: f64,
    timing: f64,
    knock: f64,
    iat: f64,
    ect: f64,
    tps: f64,
    load: f64,
    speed: f64,
    wgdc: f64,
    maf: f64,
    gear: usize,
}

impl Sim {
    fn new(seed: u64) -> Self {
        Self {
            rng: Rng(seed | 1),
            t: 0.0,
            rpm: 850.0,
            gear: 0,
            tps: 0.0,
            boost: -10.0,
            iat: 78.0,
            ect: 185.0,
            knock: 0.0,
            phase: Phase::Idle,
            phase_left: 3.0,
            shift_from: 0,
        }
    }

    fn next_phase(&mut self) {
        let r = self.rng.f();
        let (phase, dur) = match self.phase {
            Phase::Idle => (Phase::Cruise, 6.0 + r * 10.0),
            Phase::Cruise if r < 0.45 => {
                self.gear = self.gear.clamp(1, 2);
                (Phase::Pull, 30.0)
            }
            Phase::Cruise if r < 0.6 => (Phase::Decel, 4.0 + r * 4.0),
            Phase::Cruise => (Phase::Cruise, 5.0 + r * 10.0),
            Phase::Pull | Phase::Shift => (Phase::Decel, 5.0 + r * 5.0),
            Phase::Decel if r < 0.25 => (Phase::Idle, 3.0 + r * 5.0),
            Phase::Decel => (Phase::Cruise, 6.0 + r * 8.0),
        };
        self.phase = phase;
        self.phase_left = dur;
    }

    fn step(&mut self, dt: f64) -> Row {
        self.t += dt;
        self.phase_left -= dt;
        if self.phase_left <= 0.0 {
            self.next_phase();
        }
        let ratio = GEAR_RATIOS[self.gear];

        // Driver input and RPM dynamics.
        match self.phase {
            Phase::Idle => {
                self.tps += (0.0 - self.tps) * (dt * 5.0).min(1.0);
                self.rpm += (850.0 - self.rpm) * (dt * 2.0).min(1.0);
                self.gear = 0;
            }
            Phase::Cruise => {
                if self.gear < 3 && self.rpm > 2600.0 {
                    self.gear += 1;
                    self.rpm *= GEAR_RATIOS[self.gear] / ratio;
                }
                let target_tps = 14.0 + 6.0 * (self.t * 0.3).sin();
                self.tps += (target_tps - self.tps) * (dt * 2.0).min(1.0);
                let target_rpm = 2200.0 + 300.0 * (self.t * 0.11).sin();
                self.rpm += (target_rpm - self.rpm) * (dt * 0.5).min(1.0);
            }
            Phase::Pull => {
                self.tps += (100.0 - self.tps) * (dt * 12.0).min(1.0);
                // Acceleration falls with gear and rises with boost.
                let accel = (1500.0 + self.boost.max(0.0) * 90.0) / (ratio.recip() * 1.6 + 0.4);
                self.rpm += accel * dt / (1.0 + self.gear as f64 * 0.6);
                if self.rpm >= 6900.0 {
                    if self.gear >= 4 {
                        self.phase_left = 0.0;
                    } else {
                        self.shift_from = self.gear;
                        self.phase = Phase::Shift;
                        self.phase_left = 0.25;
                    }
                }
            }
            Phase::Shift => {
                self.tps += (0.0 - self.tps) * (dt * 30.0).min(1.0);
                let next = GEAR_RATIOS[self.shift_from + 1];
                let target = 6900.0 * next / GEAR_RATIOS[self.shift_from];
                self.rpm += (target - self.rpm) * (dt * 18.0).min(1.0);
                if self.phase_left <= dt {
                    self.gear = self.shift_from + 1;
                    self.phase = Phase::Pull;
                    self.phase_left = 30.0;
                }
            }
            Phase::Decel => {
                self.tps += (0.0 - self.tps) * (dt * 8.0).min(1.0);
                self.rpm += (1100.0 - self.rpm) * (dt * 0.35).min(1.0);
                if self.rpm < 1500.0 && self.gear > 1 {
                    self.gear -= 1;
                    self.rpm *= GEAR_RATIOS[self.gear] / ratio;
                }
            }
        }
        self.rpm = self.rpm.clamp(700.0, 7200.0);
        let rpm_n = (self.rpm - 800.0) / 6200.0;
        let throttle = self.tps / 100.0;

        // Turbo: spools above ~2800 rpm under load, tapers at redline.
        let spool = ((self.rpm - 2600.0) / 1400.0).clamp(0.0, 1.0);
        let taper = 1.0 - ((self.rpm - 6000.0) / 4000.0).clamp(0.0, 0.25);
        let boost_target = if throttle > 0.6 {
            22.0 * taper
        } else {
            -10.0 + 14.0 * throttle
        };
        let achievable = -11.0 + (boost_target + 11.0) * (spool * throttle).max(throttle * 0.4);
        let tau = if achievable > self.boost { 3.0 } else { 6.0 };
        self.boost += (achievable - self.boost) * (dt * tau).min(1.0);
        let boost = self.boost + self.rng.noise(0.12);

        // Fueling: closed loop at cruise, rich under boost.
        let afr = if self.boost > 2.0 {
            11.4 - (self.boost - 2.0) * 0.02
        } else if self.tps < 1.0 && self.phase == Phase::Decel {
            19.0 + self.rng.noise(0.8)
        } else {
            14.7 + 0.25 * (self.t * 7.0).sin()
        } + self.rng.noise(0.08);

        // Ignition: high at cruise, pulled under boost; occasional knock.
        let base_timing = 32.0 - self.boost.max(0.0) * 0.85 + rpm_n * 6.0;
        if self.boost > 15.0 && self.rpm > 4200.0 && self.rng.f() < 0.004 * dt * 100.0 {
            self.knock = 1.5 + self.rng.f() * 3.0;
        }
        self.knock = (self.knock - dt * 0.8).max(0.0);
        let knock = (self.knock * 4.0).round() / 4.0; // ECU reports in 0.25° steps
        let timing = base_timing - knock + self.rng.noise(0.15);

        // Temps: IAT heat-soaks under boost, recovers with airflow.
        let speed = self.rpm * MPH_PER_RPM_X_RATIO / GEAR_RATIOS[self.gear] * 0.6;
        let iat_target = 80.0 + self.boost.max(0.0) * 2.2 - speed * 0.05;
        self.iat += (iat_target - self.iat) * (dt * 0.15).min(1.0);
        self.ect += (195.0 + rpm_n * 8.0 - self.ect) * (dt * 0.01).min(1.0);

        let load = (18.0 + throttle * 50.0 + self.boost.max(-10.0) * 3.0).clamp(10.0, 160.0);
        let wgdc = if boost_target > 0.0 {
            (35.0 + (boost_target - self.boost) * 6.0).clamp(0.0, 95.0)
        } else {
            0.0
        };
        let maf = self.rpm / 7000.0 * (load / 100.0) * 260.0;

        Row {
            rpm: self.rpm + self.rng.noise(6.0),
            boost,
            boost_target,
            afr,
            timing,
            knock,
            iat: self.iat + self.rng.noise(0.1),
            ect: self.ect,
            tps: self.tps.clamp(0.0, 100.0),
            load,
            speed: speed + self.rng.noise(0.05),
            wgdc,
            maf: maf.max(2.0),
            gear: self.gear + 1,
        }
    }
}

enum Style {
    /// US-style CSV: comma, dot decimals, imperial units in the header.
    Us,
    /// EU-style: semicolon, decimal comma, metric units, lambda.
    Eu,
    /// Tab-separated with a millisecond time column and a units row.
    TsvMs,
}

struct Spec<'a> {
    file: &'a str,
    seed: u64,
    rows: usize,
    hz: f64,
    style: Style,
    dropouts: bool,
}

fn write_log(dir: &Path, spec: &Spec) -> std::io::Result<PathBuf> {
    let path = dir.join(spec.file);
    let mut w = BufWriter::with_capacity(1 << 20, File::create(&path)?);
    let mut sim = Sim::new(spec.seed);
    let dt = 1.0 / spec.hz;
    match spec.style {
        Style::Us => {
            writeln!(w, "Generated by LogShark gen-samples")?;
            writeln!(w, "Vehicle: Synthetic Turbo I4")?;
            writeln!(w)?;
            writeln!(
                w,
                "Time (s),Engine Speed (rpm),Boost (psi),Boost Target (psi),AFR,Ignition Timing (°),Knock Retard (°),IAT (°F),Coolant Temp (°F),Throttle Position (%),Engine Load (%),Vehicle Speed (mph),Wastegate Duty (%),MAF (g/s),Gear"
            )?;
        }
        Style::Eu => writeln!(
            w,
            "Zeit [s];Drehzahl [rpm];Ladedruck [mbar];Lambda;Zündwinkel [°];Klopfregelung [°];Ansauglufttemperatur [°C];Kühlmitteltemperatur [°C];Drosselklappe [%];Geschwindigkeit [km/h]"
        )?,
        Style::TsvMs => {
            writeln!(w, "Time\tRPM\tMAP\tLambda\tTiming\tKnock\tIAT\tTPS")?;
            writeln!(w, "ms\trpm\tkPa\tλ\t°\t°\t°C\t%")?;
        }
    }
    let mut rng = Rng(spec.seed ^ 0xDEAD_BEEF);
    for i in 0..spec.rows {
        let r = sim.step(dt);
        let t = i as f64 * dt;
        let drop = spec.dropouts && rng.f() < 0.0005;
        match spec.style {
            Style::Us => {
                let afr = if drop {
                    String::new()
                } else {
                    format!("{:.2}", r.afr)
                };
                writeln!(
                    w,
                    "{t:.3},{:.0},{:.2},{:.1},{afr},{:.2},{:.2},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{}",
                    r.rpm,
                    r.boost,
                    r.boost_target,
                    r.timing,
                    r.knock,
                    r.iat,
                    r.ect,
                    r.tps,
                    r.load,
                    r.speed,
                    r.wgdc,
                    r.maf,
                    r.gear
                )?;
            }
            Style::Eu => {
                let mbar = (r.boost * 68.9476 + 1013.25).max(250.0);
                let line = format!(
                    "{t:.3};{:.0};{mbar:.0};{:.3};{:.1};{:.2};{:.1};{:.1};{:.1};{:.1}",
                    r.rpm,
                    r.afr / 14.7,
                    r.timing,
                    r.knock,
                    (r.iat - 32.0) / 1.8,
                    (r.ect - 32.0) / 1.8,
                    r.tps,
                    r.speed * 1.609_344
                );
                writeln!(w, "{}", line.replace('.', ","))?;
            }
            Style::TsvMs => {
                let kpa = (r.boost * 6.894_76 + 101.325).max(25.0);
                writeln!(
                    w,
                    "{:.0}\t{:.0}\t{kpa:.1}\t{:.3}\t{:.1}\t{:.2}\t{:.1}\t{:.1}",
                    t * 1000.0 + 5_000.0,
                    r.rpm,
                    r.afr / 14.7,
                    r.timing,
                    r.knock,
                    (r.iat - 32.0) / 1.8,
                    r.tps
                )?;
            }
        }
    }
    w.flush()?;
    Ok(path)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let large = args.iter().any(|a| a == "--large");
    let dir = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("samples"));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("error: cannot create {}: {e}", dir.display());
        std::process::exit(1);
    }
    let mut specs = vec![
        Spec {
            file: "pull_3rd_gear.csv",
            seed: 3,
            rows: 1_200,
            hz: 20.0,
            style: Style::Us,
            dropouts: false,
        },
        Spec {
            file: "street_session.csv",
            seed: 42,
            rows: 12_000,
            hz: 20.0,
            style: Style::Us,
            dropouts: true,
        },
        Spec {
            file: "euro_semicolon.csv",
            seed: 7,
            rows: 6_000,
            hz: 50.0,
            style: Style::Eu,
            dropouts: false,
        },
        Spec {
            file: "timestamped_ms.tsv",
            seed: 11,
            rows: 4_000,
            hz: 25.0,
            style: Style::TsvMs,
            dropouts: false,
        },
    ];
    if large {
        specs.push(Spec {
            file: "large_1m.csv",
            seed: 1_000_000,
            rows: 1_000_000,
            hz: 100.0,
            style: Style::Us,
            dropouts: true,
        });
    }
    for spec in &specs {
        match write_log(&dir, spec) {
            Ok(p) => println!("wrote {} ({} rows)", p.display(), spec.rows),
            Err(e) => {
                eprintln!("error writing {}: {e}", spec.file);
                std::process::exit(1);
            }
        }
    }
}
