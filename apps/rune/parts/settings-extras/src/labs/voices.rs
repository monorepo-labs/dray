//! Phonon's English voices, as its download names them, and the sample of each
//! that ships with the app, so a voice is heard before its model is fetched.

/// One voice. Its `id` is its name in small letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    pub id: &'static str,
    pub name: &'static str,
    pub accent: Accent,
    pub gender: Gender,
    /// Opus, which Rune decodes itself on every system.
    pub sample: &'static [u8],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Accent {
    Us,
    Uk,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gender {
    Female,
    Male,
}

macro_rules! voices {
    ($($accent:ident $gender:ident: $($id:literal $name:literal),+;)+) => {
        /// In the order the picker lists them. The first is the default.
        pub static VOICES: &[Voice] = &[$($(Voice {
            id: $id,
            name: $name,
            accent: Accent::$accent,
            gender: Gender::$gender,
            sample: include_bytes!(concat!("../../../../../desktop/public/voice-phonon-", $id, ".ogg")),
        }),+),+];
    };
}

voices! {
    Us Female: "zoey" "Zoey", "juniper" "Juniper", "everly" "Everly", "harper" "Harper", "hadley" "Hadley", "delia" "Delia", "marlowe" "Marlowe", "brooklyn" "Brooklyn";
    Us Male: "easton" "Easton", "micah" "Micah", "trevor" "Trevor", "russell" "Russell", "preston" "Preston", "miles" "Miles", "sterling" "Sterling";
    Uk Female: "maeve" "Maeve", "freya" "Freya", "pippa" "Pippa", "elodie-rose" "Elodie-Rose", "imogen" "Imogen", "lottie" "Lottie", "bryony" "Bryony", "tilly" "Tilly";
    Uk Male: "alfie" "Alfie", "hugh" "Hugh", "edwin" "Edwin", "spencer" "Spencer", "toby" "Toby", "teddy" "Teddy", "reuben" "Reuben";
}

/// The voice picked, or the first.
pub fn voice(id: Option<&str>) -> &'static Voice {
    VOICES.iter().find(|v| Some(v.id) == id).unwrap_or(&VOICES[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_voice_is_named_once_and_heard() {
        assert_eq!(VOICES.len(), 30);
        for v in VOICES {
            assert_eq!(v.id, v.name.to_lowercase());
            assert_eq!(voice(Some(v.id)), v);
        }
        assert_eq!(voice(None).id, "zoey");
        assert_eq!(voice(Some("gone")).id, "zoey");
        let clip = rune::AudioClip::decode(VOICES[0].sample.to_vec()).unwrap();
        assert!(clip.duration().as_secs_f32() > 0.5);
    }
}
