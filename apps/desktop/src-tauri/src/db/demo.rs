//! Synthetic demo dataset for prototype presentations.
//!
//! All seeded rows use the `demo-` ID prefix so toggling demo mode off removes
//! only synthetic records and never touches real clinical data.

use std::io::Cursor;
use std::path::Path;

use image::{GrayImage, ImageFormat as ImgFormat, Luma};
use rusqlite::{params, Connection};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::audit::{self, Actor};
use crate::auth::SessionUser;
use crate::db::Db;
use crate::error::AppResult;
use crate::imaging::{images_dir, thumbnail_path, thumbnails_dir};
use crate::settings::{self, KEY_DEMO_SEED};
use crate::util::now_rfc3339;

const DEMO_PREFIX: &str = "demo-%";

pub fn is_seeded(conn: &Connection) -> AppResult<bool> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM patients WHERE id LIKE ?1)",
        [DEMO_PREFIX],
        |row| row.get(0),
    )?;
    Ok(exists)
}

pub fn set_enabled(
    db: &Db,
    data_dir: &Path,
    actor: &SessionUser,
    enabled: bool,
) -> AppResult<bool> {
    if enabled {
        seed(db, data_dir, actor)
    } else {
        unseed(db, data_dir, actor)
    }
}

fn phantom_png(seed: u32, lesion: Option<(f32, f32, f32)>, slice: f32) -> AppResult<Vec<u8>> {
    const N: u32 = 256;
    let mut img = GrayImage::new(N, N);
    let cx = N as f32 / 2.0;
    let cy = N as f32 / 2.0 + 4.0;
    let scale = 1.0 - (slice - 0.5).abs() * 0.35;
    let ax = 92.0 * scale;
    let ay = 112.0 * scale;
    let mut rng = seed.wrapping_mul(9301).wrapping_add(49297);
    let mut next_noise = || -> f32 {
        rng = rng.wrapping_mul(9301).wrapping_add(49297) % 233280;
        rng as f32 / 233280.0
    };

    for y in 0..N {
        for x in 0..N {
            let dx = (x as f32 - cx) / ax;
            let dy = (y as f32 - cy) / ay;
            let r = (dx * dx + dy * dy).sqrt();
            let mut v: f32 = if (1.0..1.08).contains(&r) {
                820.0
            } else if (0.93..1.0).contains(&r) {
                240.0
            } else if r < 0.93 {
                let angle = dy.atan2(dx);
                let gyri = 0.04 * (angle * 18.0 + seed as f32).sin();
                let mut brain = if r > 0.72 + gyri { 520.0 } else { 690.0 };
                let vx = (x as f32 - cx).abs() - 14.0 * scale;
                let vy = y as f32 - cy + 6.0;
                if (vx * vx) / 90.0 + (vy * vy) / 900.0 < 1.0 {
                    brain = 170.0;
                }
                if (x as f32 - cx).abs() < 1.2 && r < 0.88 {
                    brain = 300.0;
                }
                brain
            } else {
                20.0
            };
            if let Some((lx, ly, lr)) = lesion {
                let d = ((x as f32 - lx).powi(2) + (y as f32 - ly).powi(2)).sqrt();
                if d < lr {
                    v = if d > lr * 0.68 { 930.0 } else { 380.0 };
                } else if d < lr * 1.6 {
                    v = v.min(600.0) - 40.0;
                }
            }
            let px = ((v + (next_noise() - 0.5) * 36.0) / 1000.0 * 255.0).clamp(0.0, 255.0) as u8;
            img.put_pixel(x, y, Luma([px]));
        }
    }

    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImgFormat::Png)
        .map_err(|e| crate::error::AppError::internal(format!("demo png: {e}")))?;
    Ok(out)
}

fn phantom_activation_json(seed: u32, lesion: Option<(f32, f32, f32)>) -> String {
    const SIZE: usize = 14;
    let mut rng = seed.wrapping_add(7).wrapping_mul(9301).wrapping_add(49297);
    let mut values = Vec::with_capacity(SIZE * SIZE);
    for y in 0..SIZE {
        for x in 0..SIZE {
            rng = rng.wrapping_mul(9301).wrapping_add(49297) % 233280;
            let mut v = (rng as f32 / 233280.0) * 0.12;
            if let Some((lx, ly, lr)) = lesion {
                let px = ((x as f32 + 0.5) / SIZE as f32) * 256.0;
                let py = ((y as f32 + 0.5) / SIZE as f32) * 256.0;
                let d = ((px - lx).powi(2) + (py - ly).powi(2)).sqrt();
                let sigma = lr * 1.4;
                v = v.max((-(d * d) / (2.0 * sigma * sigma)).exp());
            }
            values.push((v * 10000.0).round() / 10000.0);
        }
    }
    json!({ "width": SIZE, "height": SIZE, "values": values }).to_string()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn seed(db: &Db, data_dir: &Path, actor: &SessionUser) -> AppResult<bool> {
    if db.with(|c| is_seeded(c))? {
        db.transaction(|tx| settings::set_value(tx, KEY_DEMO_SEED, "true", Some(&actor.id)))?;
        return Ok(true);
    }

    std::fs::create_dir_all(images_dir(data_dir))?;
    std::fs::create_dir_all(thumbnails_dir(data_dir))?;

    type ImageSpec<'a> = (
        &'a str,
        &'a str,
        i64,
        &'a str,
        u32,
        Option<(f32, f32, f32)>,
        f32,
    );
    let image_specs: [ImageSpec<'_>; 6] = [
        (
            "demo-i-1",
            "demo-e-1",
            1,
            "T1C_axial_014.png",
            1,
            Some((158.0, 112.0, 18.0)),
            0.45,
        ),
        (
            "demo-i-2",
            "demo-e-1",
            2,
            "T1C_axial_015.png",
            2,
            Some((158.0, 112.0, 16.0)),
            0.52,
        ),
        (
            "demo-i-3",
            "demo-e-2",
            1,
            "FLAIR_axial_009.png",
            3,
            Some((102.0, 134.0, 12.0)),
            0.48,
        ),
        (
            "demo-i-4",
            "demo-e-2",
            2,
            "FLAIR_axial_010.png",
            4,
            None,
            0.55,
        ),
        ("demo-i-5", "demo-e-3", 1, "T2_axial_012.png", 5, None, 0.50),
        (
            "demo-i-6",
            "demo-e-4",
            1,
            "T1C_followup_011.png",
            6,
            Some((156.0, 114.0, 14.0)),
            0.46,
        ),
    ];

    let mut prepared = Vec::with_capacity(image_specs.len());
    for (id, exam_id, seq, name, seed_num, lesion, slice) in image_specs {
        let bytes = phantom_png(seed_num, lesion, slice)?;
        let relative = format!("images/{id}.png");
        std::fs::write(data_dir.join(&relative), &bytes)?;
        std::fs::write(thumbnail_path(data_dir, id), &bytes)?;
        prepared.push((
            id,
            exam_id,
            seq,
            name,
            relative,
            sha256_hex(&bytes),
            bytes.len() as i64,
        ));
    }

    let now = now_rfc3339();
    let today = &now[..10];

    db.transaction(|tx| {
        let patients = [
            ("demo-p-1", "DEMO-1001", "Hanna", "Lindqvist", "female", "1968-03-14", Some("Demo patient — ring-enhancing lesion case.")),
            ("demo-p-2", "DEMO-1002", "Kwame", "Mensah", "male", "1979-11-02", None),
            ("demo-p-3", "DEMO-1003", "Yuki", "Takahashi", "female", "1991-06-27", None),
            ("demo-p-4", "DEMO-1004", "Siobhan", "O'Connell", "female", "1972-12-11", None),
        ];
        for (id, mrn, given, family, sex, dob, notes) in patients {
            tx.execute(
                "INSERT OR IGNORE INTO patients (id, mrn, given_name, family_name, sex, birth_date, phone, notes, created_at, updated_at, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8, ?8, ?9)",
                params![id, mrn, given, family, sex, dob, notes, now, actor.id],
            )?;
        }

        let exams = [
            ("demo-e-1", "ACC-DEMO-001", "demo-p-1", "MRI Brain w/ contrast", "New-onset focal deficit", "stat", "awaiting_review", None::<&str>),
            ("demo-e-2", "ACC-DEMO-002", "demo-p-2", "MRI Brain w/o contrast", "Persistent headache", "urgent", "awaiting_review", None),
            ("demo-e-3", "ACC-DEMO-003", "demo-p-3", "MRI Brain — headache protocol", "Migraine workup", "routine", "ready", None),
            ("demo-e-4", "ACC-DEMO-004", "demo-p-4", "MRI Brain follow-up", "Post-resection surveillance", "routine", "finalized", Some(now.as_str())),
        ];
        for (id, acc, pid, desc, ind, prio, status, finalized) in exams {
            tx.execute(
                "INSERT OR IGNORE INTO examinations (id, accession_number, patient_id, modality, body_part, description, clinical_indication, referring_physician, priority, study_date, status, created_at, updated_at, created_by, finalized_at, finalized_by)
                 VALUES (?1, ?2, ?3, 'MR', 'BRAIN', ?4, ?5, 'Dr. Demo Referrer', ?6, ?7, ?8, ?9, ?9, ?10, ?11, ?12)",
                params![id, acc, pid, desc, ind, prio, today, status, now, actor.id, finalized, finalized.map(|_| actor.id.as_str())],
            )?;
        }

        for (id, exam_id, seq, name, rel, sha, size) in &prepared {
            tx.execute(
                "INSERT OR IGNORE INTO images (id, exam_id, seq, original_name, stored_file, frame_index, format, sha256, file_size, width, height, bits_stored, is_color, window_center, window_width, value_min, value_max, invert, metadata, warnings, imported_at, imported_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, 'png', ?6, ?7, 256, 256, 8, 0, 128.0, 255.0, 0.0, 255.0, 0, '{}', '[]', ?8, ?9)",
                params![id, exam_id, seq, name, rel, sha, size, now, actor.id],
            )?;
        }

        let analyses = [
            ("demo-a-1", "demo-i-1", "demo-e-1", 0.94_f64, "positive", "Tumor suspected", 1, Some((158.0, 112.0, 18.0))),
            ("demo-a-2", "demo-i-2", "demo-e-1", 0.88_f64, "positive", "Tumor suspected", 2, Some((158.0, 112.0, 16.0))),
            ("demo-a-3", "demo-i-3", "demo-e-2", 0.52_f64, "indeterminate", "Indeterminate", 3, Some((102.0, 134.0, 12.0))),
            ("demo-a-4", "demo-i-6", "demo-e-4", 0.91_f64, "positive", "Tumor suspected", 6, Some((156.0, 114.0, 14.0))),
        ];
        for (id, img_id, exam_id, prob, verdict, label, seed_num, lesion) in analyses {
            let map = phantom_activation_json(seed_num, lesion);
            tx.execute(
                "INSERT OR IGNORE INTO analyses (id, image_id, exam_id, status, model_id, model_name, model_version, model_fixture, probability, verdict, predicted_label, threshold, low_confidence_band, activation_map, activation_label, latency_ms, created_at, created_by)
                 VALUES (?1, ?2, ?3, 'completed', 'demo-model', 'NeuroScan Demo Classifier', '1.0.0-demo', 1, ?4, ?5, ?6, 0.65, 0.15, ?7, ?6, 42, ?8, ?9)",
                params![id, img_id, exam_id, prob, verdict, label, map, now, actor.id],
            )?;
        }

        tx.execute(
            "INSERT OR IGNORE INTO reviews (id, exam_id, version, status, impression, ai_agreement, findings, recommendation, author_id, created_at, updated_at, signed_at, signed_by)
             VALUES ('demo-r-1', 'demo-e-4', 1, 'signed', 'tumor_suspected', 'agree', 'Synthetic demo finding: right frontal ring-enhancing focus.', 'Demo follow-up recommendation.', ?1, ?2, ?2, ?2, ?1)",
            params![actor.id, now],
        )?;

        settings::set_value(tx, KEY_DEMO_SEED, "true", Some(&actor.id))?;
        audit::record(
            tx,
            Actor::User(actor),
            "demo_data_enabled",
            None,
            json!({ "patients": 4, "examinations": 4, "images": 6 }),
        )?;
        Ok(())
    })?;

    Ok(true)
}

fn unseed(db: &Db, data_dir: &Path, actor: &SessionUser) -> AppResult<bool> {
    let files: Vec<(String, String)> = db.with(|conn| {
        let mut stmt = conn.prepare("SELECT id, stored_file FROM images WHERE id LIKE ?1")?;
        let rows = stmt
            .query_map([DEMO_PREFIX], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })?;

    for (id, stored_file) in files {
        let _ = std::fs::remove_file(data_dir.join(&stored_file));
        let _ = std::fs::remove_file(thumbnail_path(data_dir, &id));
    }

    db.transaction(|tx| {
        tx.execute("DELETE FROM reviews WHERE id LIKE ?1", [DEMO_PREFIX])?;
        tx.execute("DELETE FROM analyses WHERE id LIKE ?1", [DEMO_PREFIX])?;
        tx.execute("DELETE FROM images WHERE id LIKE ?1", [DEMO_PREFIX])?;
        tx.execute("DELETE FROM examinations WHERE id LIKE ?1", [DEMO_PREFIX])?;
        tx.execute(
            "DELETE FROM patients WHERE id LIKE ?1 AND id NOT IN (SELECT patient_id FROM examinations)",
            [DEMO_PREFIX],
        )?;
        settings::set_value(tx, KEY_DEMO_SEED, "false", Some(&actor.id))?;
        audit::record(tx, Actor::User(actor), "demo_data_disabled", None, json!({}))?;
        Ok(())
    })?;

    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::Role;

    #[test]
    fn toggle_demo_data_roundtrip() {
        let dir =
            std::env::temp_dir().join(format!("neuroscan-demo-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir.join("test.db")).unwrap();
        db.with(|c| {
            crate::db::seed_user(c, "u-admin");
            Ok(())
        })
        .unwrap();
        let actor = SessionUser {
            id: "u-admin".into(),
            username: "admin".into(),
            full_name: "Admin".into(),
            role: Role::Admin,
            must_change_password: false,
        };

        assert!(!db.with(|c| is_seeded(c)).unwrap());
        assert!(set_enabled(&db, &dir, &actor, true).unwrap());
        assert!(db.with(|c| is_seeded(c)).unwrap());
        assert!(dir.join("images/demo-i-1.png").is_file());

        assert!(!set_enabled(&db, &dir, &actor, false).unwrap());
        assert!(!db.with(|c| is_seeded(c)).unwrap());
        assert!(!dir.join("images/demo-i-1.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
