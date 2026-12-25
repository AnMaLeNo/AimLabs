//! La mise en page de `catalog.json` : un fichier qu'on peut lire, et où un personnage de plus n'ajoute que quelques lignes.

const LINE: usize = 140;
const INDENT: usize = 2;

/// Déplie un JSON compact : ce qui tient sur une ligne y reste.
pub(crate) fn lay_out(json: &str) -> String {
    let mut text = String::new();
    unfold(json, 0, &mut text);
    text.push('\n');
    text
}

fn unfold(json: &str, margin: usize, text: &mut String) {
    if !json.starts_with(['{', '[']) || margin + json.len() <= LINE {
        text.push_str(json);
        return;
    }
    let new_line = |margin: usize| format!("\n{:margin$}", "");
    let (open, content, close) = (&json[..1], &json[1..json.len() - 1], &json[json.len() - 1..]);
    text.push_str(open);
    for (index, item) in items(content).into_iter().enumerate() {
        text.push_str(if index == 0 { "" } else { "," });
        text.push_str(&new_line(margin + INDENT));
        let key = if open == "{" { item.find("\":").map_or(0, |quote| quote + 2) } else { 0 };
        text.push_str(&item[..key]);
        text.push_str(if key == 0 { "" } else { " " });
        unfold(&item[key..], margin + INDENT, text);
    }
    text.push_str(&new_line(margin));
    text.push_str(close);
}

/// Les éléments d'une liste ou d'un objet, sans ce qui les entoure.
fn items(content: &str) -> Vec<&str> {
    let (mut depth, mut in_text, mut escaped) = (0, false, false);
    let separates = move |character: char| {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => in_text = !in_text,
            '{' | '[' if !in_text => depth += 1,
            '}' | ']' if !in_text => depth -= 1,
            _ => {}
        }
        character == ',' && depth == 0 && !in_text
    };
    content.split(separates).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn a_long_value_unfolds_and_still_says_the_same() {
        let short = json!({"mesh": 0, "material": "a, \"b\": {c]"});
        let long =
            json!({"file": "x".repeat(90), "parts": [short, short, [1.5, -2]], "empty": {}, "note": "y\\".repeat(30)});
        let text = lay_out(&long.to_string());
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), long);
        assert!(text.lines().all(|line| line.len() <= LINE), "{text}");
        assert_eq!(lay_out(&short.to_string()), format!("{short}\n"));
    }
}
