//! Store only a sealed CAM++ embedding. A profile never enters chat context.
use crate::{state::Store, App, Result};
use base64::{engine::general_purpose::STANDARD, Engine};

const MAGIC: &[u8] = b"hotdog-campplus-v1\0";
const SIZE: usize = 192;
const INVALID: &str = "声纹不可用，请重新录入或关闭声纹筛选";

impl Store {
    pub(super) fn open_speaker_profile(&self, blob: &str) -> Result<Vec<f32>> {
        if blob.len() > 16384 {
            return Err(INVALID.into());
        }
        let bytes = STANDARD.decode(blob).map_err(|_| INVALID)?;
        let data = self.vault.as_ref().ok_or(INVALID)?(false, &bytes).map_err(|_| INVALID)?;
        let encoded = data
            .strip_prefix(MAGIC)
            .filter(|v| v.len() == SIZE * 4)
            .ok_or(INVALID)?;
        let result: Vec<_> = encoded
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        validate(&result)?;
        Ok(result)
    }
}

fn validate(features: &[f32]) -> Result<()> {
    let norm = features.iter().map(|x| x * x).sum::<f32>();
    if features.len() != SIZE || !(0.99..=1.01).contains(&norm) {
        return Err(INVALID.into());
    }
    Ok(())
}

impl App {
    pub fn seal_speaker(&self, features: &[f32]) -> Result<String> {
        validate(features)?;
        let mut data = MAGIC.to_vec();
        data.extend(features.iter().flat_map(|x| x.to_le_bytes()));
        let store = self.store.lock().unwrap();
        Ok(STANDARD.encode(store.vault.as_ref().ok_or(INVALID)?(true, &data)?))
    }
    pub fn speaker_reference(&self) -> Result<Option<Vec<f32>>> {
        let store = self.store.lock().unwrap();
        let voice = &store.data.voice;
        voice
            .speaker_filter
            .then(|| store.open_speaker_profile(&voice.speaker_profile))
            .transpose()
    }
}

#[test]
fn profile_is_private_validated_and_removable() {
    use serde_json::{json, Value};
    let dir = std::env::temp_dir().join(crate::token());
    let open = || {
        App::with_vault(
            &dir,
            Some(Box::new(|_, v| Ok(v.iter().map(|b| b ^ 67).collect()))),
        )
        .unwrap()
    };
    let app = open();
    let mut v = vec![0.; SIZE];
    v[0] = 1.;
    let blob = app.seal_speaker(&v).unwrap();
    let mut state = app.api("/api/state", &Value::Null).unwrap();
    state["voice"]["speakerFilter"] = json!(true);
    assert!(app.api("/api/settings", &state).is_err());
    state["voice"]["speakerProfile"] = json!(&blob);
    let saved = app.api("/api/settings", &state).unwrap();
    assert_eq!(saved["speakerEnrolled"], true);
    assert!(!saved.to_string().contains(&blob));
    drop(app);
    let app = open();
    assert_eq!(app.speaker_reference().unwrap().unwrap(), v);
    state["voice"]["speakerProfile"] = json!("corrupt");
    assert!(app.api("/api/settings", &state).is_err());
    let mut disabled = saved;
    disabled["voice"]["speakerFilter"] = json!(false);
    assert_eq!(
        app.api("/api/settings", &disabled).unwrap()["speakerEnrolled"],
        true
    );
    assert!(app.speaker_reference().unwrap().is_none());
    disabled["voice"]["speakerProfile"] = json!("");
    assert_eq!(
        app.api("/api/settings", &disabled).unwrap()["speakerEnrolled"],
        false
    );
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}
