//! The languages TinyASR speaks, and the pack each one lives in.
//!
//! It recognizes one language at a time, the one it is told to expect, so the
//! reader picks theirs and only the pack holding it is downloaded. Codes are
//! the ones the pack files name; a script or a dialect is a pick of its own,
//! since it is written differently. Where two packs hold a language, this is
//! the one its authors publish their benchmark with.

use serde::Serialize;
use ts_rs::TS;

use super::catalog::File;

/// Where its files sit under the models directory, so a delete is one folder.
pub const DIR: &str = "tinyasr";

/// Told to expect until the reader picks another.
pub const DEFAULT: &str = "en";

/// A language the reader can tell a model to expect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SpokenLanguage {
    pub code: &'static str,
    pub name: &'static str,
    #[serde(skip)]
    pub pack: &'static str,
}

/// One published file, gzipped as it is on disk.
struct Pack {
    name: &'static str,
    size_bytes: u64,
    sha256: &'static str,
}

/// Silero's voice detector, which every pack needs beside it.
const VAD: Pack = pack("silero_vad.onnx", 1_936_861, "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13");

/// The files one language needs, the pack last.
pub fn files(language: &SpokenLanguage, url: impl Fn(&str) -> String) -> Vec<File> {
    let pack = PACKS.iter().find(|p| p.name == language.pack).expect("a language names a pack");
    [(&VAD, VAD.name.to_string()), (pack, format!("{}.tzf", pack.name))]
        .into_iter()
        .map(|(pack, name)| File {
            path: format!("{DIR}/{name}.gz"),
            url: url(&format!("models/{name}.gz")),
            size_bytes: pack.size_bytes,
            sha256: pack.sha256,
        })
        .collect()
}

/// The language with this code.
pub fn find(code: &str) -> Option<&'static SpokenLanguage> {
    LANGUAGES.iter().find(|l| l.code == code)
}

const fn lang(code: &'static str, name: &'static str, pack: &'static str) -> SpokenLanguage {
    SpokenLanguage { code, name, pack }
}

const fn pack(name: &'static str, size_bytes: u64, sha256: &'static str) -> Pack {
    Pack { name, size_bytes, sha256 }
}

/// By name, as the menu lists them.
pub const LANGUAGES: &[SpokenLanguage] = &[
    lang("af", "Afrikaans", "nl-sv-no-da-is-af"),
    lang("sq", "Albanian", "ro-sq"),
    lang("am", "Amharic", "am"),
    lang("ar", "Arabic", "ar"),
    lang("ar-DZ", "Arabic (Algeria)", "ar"),
    lang("ar-EG", "Arabic (Egypt)", "ar"),
    lang("ar-Gulf", "Arabic (Gulf)", "ar"),
    lang("ar-IQ", "Arabic (Iraq)", "ar"),
    lang("ar-Levantine", "Arabic (Levant)", "ar"),
    lang("ar-LY", "Arabic (Libya)", "ar"),
    lang("ar-MR", "Arabic (Mauritania)", "ar"),
    lang("ar-MA", "Arabic (Morocco)", "ar"),
    lang("ar-SD", "Arabic (Sudan)", "ar"),
    lang("ar-TN", "Arabic (Tunisia)", "ar"),
    lang("ar-YE", "Arabic (Yemen)", "ar"),
    lang("hy", "Armenian", "ka-hy"),
    lang("as", "Assamese", "gu-bn-pa-si-or-as"),
    lang("az", "Azerbaijani", "tr-az"),
    lang("ba", "Bashkir", "tt-ba"),
    lang("be", "Belarusian", "be"),
    lang("bn", "Bengali", "bn"),
    lang("bs", "Bosnian", "bg-sr-hr-bs-sl-mk"),
    lang("bg", "Bulgarian", "bg-sr-hr-bs-sl-mk"),
    lang("my", "Burmese", "my"),
    lang("yue", "Cantonese", "yue"),
    lang("zh-Hans", "Chinese (Simplified)", "zh"),
    lang("zh-Hant", "Chinese (Traditional)", "zh"),
    lang("hr", "Croatian", "bg-sr-hr-bs-sl-mk"),
    lang("cs", "Czech", "pl-cs-sk"),
    lang("da", "Danish", "nl-sv-no-da-is-af"),
    lang("nl", "Dutch", "nl-sv-no-da-is-af"),
    lang("en", "English", "en-ru-uk"),
    lang("et", "Estonian", "hu-fi-et"),
    lang("fi", "Finnish", "hu-fi-et"),
    lang("fr", "French", "fr-de"),
    lang("ka", "Georgian", "ka-hy"),
    lang("de", "German", "fr-de"),
    lang("el", "Greek", "el"),
    lang("gu", "Gujarati", "gu-bn-pa-si-or-as"),
    lang("he", "Hebrew", "he"),
    lang("hi", "Hindi", "hi-mr-ur"),
    lang("hi-Deva", "Hindi (Devanagari only)", "hi-mr-ur"),
    lang("hu", "Hungarian", "hu-fi-et"),
    lang("is", "Icelandic", "nl-sv-no-da-is-af"),
    lang("id", "Indonesian", "id-ms"),
    lang("it", "Italian", "en-es-it-pt"),
    lang("ja", "Japanese", "ja"),
    lang("ja-Hira", "Japanese (Hiragana)", "ja"),
    lang("ja-Kana", "Japanese (Katakana)", "ja"),
    lang("kn", "Kannada", "ta-te-kn-ml"),
    lang("kk", "Kazakh", "kk-ky"),
    lang("km", "Khmer", "en-km"),
    lang("ko", "Korean", "ko"),
    lang("ku-Kurmanji", "Kurdish (Kurmanji)", "ku"),
    lang("ku-Sorani", "Kurdish (Sorani)", "ku"),
    lang("ky", "Kyrgyz", "kk-ky"),
    lang("lo", "Lao", "th-lo"),
    lang("lv", "Latvian", "lt-lv"),
    lang("lt", "Lithuanian", "lt-lv"),
    lang("mk", "Macedonian", "bg-sr-hr-bs-sl-mk"),
    lang("ms", "Malay", "id-ms"),
    lang("ml", "Malayalam", "ta-te-kn-ml"),
    lang("mr", "Marathi", "hi-mr-ur"),
    lang("mr-Deva", "Marathi (Devanagari only)", "hi-mr-ur"),
    lang("mn", "Mongolian", "mn"),
    lang("no-Bokmål", "Norwegian (Bokmål)", "nl-sv-no-da-is-af"),
    lang("no-Nynorsk", "Norwegian (Nynorsk)", "nl-sv-no-da-is-af"),
    lang("or", "Odia", "gu-bn-pa-si-or-as"),
    lang("fa", "Persian", "fa"),
    lang("pl", "Polish", "pl-cs-sk"),
    lang("pt", "Portuguese", "en-es-it-pt"),
    lang("pa", "Punjabi", "gu-bn-pa-si-or-as"),
    lang("ro", "Romanian", "ro-sq"),
    lang("ru", "Russian", "en-ru-uk"),
    lang("sr", "Serbian (Cyrillic)", "bg-sr-hr-bs-sl-mk"),
    lang("sr_latn", "Serbian (Latin)", "bg-sr-hr-bs-sl-mk"),
    lang("si", "Sinhala", "gu-bn-pa-si-or-as"),
    lang("sk", "Slovak", "pl-cs-sk"),
    lang("sl", "Slovenian", "bg-sr-hr-bs-sl-mk"),
    lang("es", "Spanish", "en-es-it-pt"),
    lang("sv", "Swedish", "nl-sv-no-da-is-af"),
    lang("tg", "Tajik", "tg"),
    lang("ta", "Tamil", "ta-te-kn-ml"),
    lang("tt", "Tatar", "tt-ba"),
    lang("te", "Telugu", "ta-te-kn-ml"),
    lang("th", "Thai", "th-lo"),
    lang("tr", "Turkish", "tr-az"),
    lang("tk", "Turkmen", "tk"),
    lang("uk", "Ukrainian", "en-ru-uk"),
    lang("ur", "Urdu", "hi-mr-ur"),
    lang("uz-Cyrl", "Uzbek (Cyrillic)", "uz"),
    lang("uz-Latn", "Uzbek (Latin)", "uz"),
    lang("uz-Latin-Russian", "Uzbek (mixed with Russian)", "uz"),
    lang("vi", "Vietnamese", "vi"),
];

const PACKS: &[Pack] = &[
    pack("am", 36_730_123, "51a75b6df8bdc1b1d220015c5a9849499dfe63b8e1c59b7e9d4fa5777f6bb827"),
    pack("ar", 31_288_180, "ab77dcb6a17fd2b4b0d0ecf1534f6b1147ab28dbabcd6e5a4c4340bdd5eeb4e3"),
    pack("be", 36_771_925, "550c75a2e67f7d9a8f9a294a30d174ea3d4e6823035ce7905581f034c406f744"),
    pack("bg-sr-hr-bs-sl-mk", 36_792_910, "5a0818f88129b4ca15a6e5684901329a056661d9b8b8025d69ac8bb242d9d189"),
    pack("bn", 35_834_382, "acf676cdf33b97072f83224a5af7af105f1a4d86d7e448b6a4afc5d387cba791"),
    pack("el", 35_845_004, "d3f8672c1908d2bcc34c92ee33b32ea89deea0c0e94559b923d5b4a7f3cc2361"),
    pack("en-es-it-pt", 32_201_841, "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20"),
    pack("en-km", 30_127_841, "3c967ecf85208ef859f8610084df306b844f01a82f072aeda1413f960774d590"),
    pack("en-ru-uk", 33_400_935, "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53"),
    pack("fa", 35_815_690, "88dce8f9af55e337f325834222808017fe5764a35e5a8ac52375b4779808e71f"),
    pack("fr-de", 32_274_593, "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226"),
    pack("gu-bn-pa-si-or-as", 38_290_793, "5199fb8981ed019731d7baa1b078043607814b9c10ee76f0ef741a4583d9c83d"),
    pack("he", 37_799_563, "dcda824d137c690816796803af6dfccaab82beb3a1d9387e446803b12aa2d365"),
    pack("hi-mr-ur", 31_845_582, "e3e961db0dfb0fc7508b70015280a1e7aae97d5a458840ca08b7d475e59a94ed"),
    pack("hu-fi-et", 37_774_766, "1a9748a89206e1dd0d34111d36e9c26e6ce81118da9258287601adcaaebca353"),
    pack("id-ms", 31_307_736, "5f4dc3a9a59b4ffbac3dfcef3cbd487c1859cb3967f38c1400e7a85230ae7eac"),
    pack("ja", 38_764_152, "a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7"),
    pack("ka-hy", 36_813_389, "28977ea8f4dae34968e1bc8f717dc8c34773fdbad97e5991c4fa369e22e5d73b"),
    pack("kk-ky", 37_766_858, "9af0bc3bb49824d7c5e02a9f81118b19d5d8984af75479a8ab18e8e0ccc7bd12"),
    pack("ko", 37_771_646, "90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0"),
    pack("ku", 36_787_158, "142e1985f19571e75761fecd7d40d27d67f6c21090e4245cdebbb28205b08ae8"),
    pack("lt-lv", 36_807_639, "908d833e27a77289c20ff114b9567e45836d33eb7b79af037df649906b7d6991"),
    pack("mn", 36_715_471, "4ad0c074a4996f2e7de27a96504b5967fb53dc218b1c701c7c7b34d87f50f295"),
    pack("my", 35_838_550, "d0deec7b8c745e5f66424c3b98e745d300b0c5f881372a040216dfcbdffda7ce"),
    pack("nl-sv-no-da-is-af", 38_278_216, "f3953e13b986071c11fc333ae6d9ca973fc0a67e9364fb5203e4ac7082e8d234"),
    pack("pl-cs-sk", 31_813_763, "66ecf9a7b787e9dc77e8b1eb56357e38f309101ea8c531825b34961f8da891fd"),
    pack("ro-sq", 36_809_390, "3ded1e7a2330cf38ebabbf1521d90f91ab6f3c32fbf01be009910fc190546d91"),
    pack("ta-te-kn-ml", 38_749_394, "650a602c38c3472f0edc7aed79419fa059dc1b8887dc2e49e2333503add04853"),
    pack("tg", 36_742_394, "362f72d70df36b7c7dfeb78b440165d2c3035468dcb39eed0997aa371ebe2f69"),
    pack("th-lo", 36_804_870, "0293cfe94a3a344c308365e348570427d6436f7bcc737da961d69eedc4c2b7d8"),
    pack("tk", 36_778_359, "17c8a03f92f6a80f3d20536fea81b685b8fe801f7b2226c767cf0f27fb27c967"),
    pack("tr-az", 31_313_496, "8c24de3262e4615cb0734a32be7ebf9e48eaddf60d9a9bfd4f95d16bb0691a78"),
    pack("tt-ba", 37_754_681, "3417ec872ce7cd9fff0935534a01d788d05b66d5c3e1b6c84f2b46d020442052"),
    pack("uz", 34_192_838, "28593eb4d94907077162a508c3953913e25ee1ae7e1c49888812e86e4a955546"),
    pack("vi", 36_794_068, "57435cb0ccc03aabd571b15fe550dcb5474f7abc75d4e7f541aaa7d5cf6d25fe"),
    pack("yue", 39_728_127, "8e7cce5aed5c546930259bb7f0eb5073b72194c2a403775b5b30e00c32fec29e"),
    pack("zh", 37_248_428, "533cd1ccf30fc6f4e0308dfa81f80f0323bacc51a927c1850a24e7a8e176bb59"),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_language_has_its_pack_and_every_pack_a_language() {
        let named: BTreeSet<_> = LANGUAGES.iter().map(|l| l.pack).collect();
        let held: BTreeSet<_> = PACKS.iter().map(|p| p.name).collect();
        assert_eq!(named, held);
        assert_eq!(held.len(), PACKS.len(), "a pack is listed twice");
        let codes: BTreeSet<_> = LANGUAGES.iter().map(|l| l.code).collect();
        assert_eq!(codes.len(), LANGUAGES.len(), "a code is listed twice");
        assert!(find(DEFAULT).is_some());
    }

    #[test]
    fn languages_are_listed_by_name() {
        assert!(LANGUAGES.is_sorted_by_key(|l| l.name));
    }

    #[test]
    fn hashes_are_well_formed() {
        for p in PACKS.iter().chain([&VAD]) {
            assert!(p.sha256.len() == 64 && p.sha256.chars().all(|c| c.is_ascii_hexdigit()), "{}", p.name);
            assert!(p.size_bytes > 0, "{}", p.name);
        }
    }
}
