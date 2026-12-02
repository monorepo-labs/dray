//! One line per event on stdout, logfmt: journald keeps stdout, and a drop is
//! diagnosed afterwards by lining these lines up with a server's own log.

use std::fmt::Write;

/// Writes one event; reach for [`log!`] instead, which builds the fields.
pub fn line(event: &str, fields: &[(&str, String)]) {
    println!("{} {}", chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ"), format(event, fields));
}

fn format(event: &str, fields: &[(&str, String)]) -> String {
    let mut out = event.to_string();
    for (key, value) in fields {
        // Quoted with escapes wherever a value could pass for more fields or a
        // new line: a visitor's SNI is anyone's bytes.
        if value.is_empty() || value.contains([' ', '"', '=']) || value.chars().any(char::is_control) {
            let _ = write!(out, " {key}={value:?}");
        } else {
            let _ = write!(out, " {key}={value}");
        }
    }
    out
}

/// `log!("bridge.attach", id = id, peer = peer)`. Never pass a key or token.
#[macro_export]
macro_rules! log {
    ($event:expr $(, $key:ident = $value:expr)* $(,)?) => {
        $crate::log::line($event, &[$((stringify!($key), ($value).to_string())),*])
    };
}

#[cfg(test)]
mod tests {
    use super::format;

    #[test]
    fn a_value_cannot_forge_a_line_or_a_field() {
        let sni = "x.relay.test\n2026-01-01T00:00:00Z bridge.attach id=fake".to_string();
        let out = format("visitor.refused", &[("sni", sni), ("reason", "bad".into())]);
        assert!(!out.contains('\n'), "{out}");
        assert!(out.starts_with("visitor.refused sni=\"x.relay.test\\n"), "{out}");
        assert!(out.ends_with(" reason=bad"), "{out}");
    }
}
