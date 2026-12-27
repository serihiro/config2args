use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::env;
use std::fs::File;
use std::io::prelude::*;

const MULTIPLE_LINE: &str = "--multiple_line";
const CONTINUATION: &str = " \\\n";

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(config_file_path) = args.iter().find(|arg| *arg != MULTIPLE_LINE) else {
        println!("usage: config2args /path/to/config.json [{MULTIPLE_LINE}]");
        std::process::exit(1);
    };

    let config = parse_json_file(config_file_path)?;
    let multiple_line = args.iter().any(|arg| arg == MULTIPLE_LINE);
    let raw_string = generate_args_string(&config, multiple_line);

    if config_file_path.ends_with(".tera") {
        let result = eval_as_tera_template(&raw_string, multiple_line)?;
        println!("{result}");
    } else {
        println!("{raw_string}");
    }

    Ok(())
}

fn parse_json_file(file_path: &str) -> anyhow::Result<Value> {
    let mut file = File::open(file_path)?;

    let mut raw_json_contents = String::new();
    file.read_to_string(&mut raw_json_contents)?;

    let config = serde_json::from_str(&raw_json_contents)?;

    Ok(config)
}

fn generate_args_string(config: &Value, multiple_line: bool) -> String {
    format_args_with_prefix(config, "", multiple_line)
}

fn format_args_with_prefix(config: &Value, prefix: &str, multiple_line: bool) -> String {
    let Some(items) = config.as_object() else {
        return match config {
            Value::Null | Value::Bool(_) => String::new(),
            _ => format_value(config).trim_end().to_string(),
        };
    };

    let mut args = Vec::new();
    for (key, item) in items {
        let name = format!("{prefix}{key}");
        let arg = if item.is_object() {
            format_args_with_prefix(item, &format!("{name}."), multiple_line)
        } else if name.starts_with('_') {
            if item.is_null() {
                continue;
            }
            format_value(item)
        } else {
            let dash = if name.len() == 1 { "-" } else { "--" };
            let flag = format!("{dash}{name}");
            if item.is_null() {
                flag
            } else {
                format!("{flag} {}", format_value(item))
            }
        };

        if !multiple_line || !arg.trim().is_empty() {
            args.push(arg);
        }
    }
    let separator = if multiple_line { CONTINUATION } else { " " };
    args.join(separator).trim_end().to_string()
}

fn format_value(item: &Value) -> String {
    match item {
        Value::Number(value) => value.as_f64().unwrap().to_string(),
        Value::String(value) => value.clone(),
        Value::Array(values) => convert_vec_to_string_vec(values).join(" "),
        _ => panic!(
            "Only number, string, array and object are supported as an item of json config file."
        ),
    }
}

fn convert_vec_to_string_vec(vec: &[Value]) -> Vec<String> {
    let mut result = Vec::new();
    for item in vec {
        if item.is_number() {
            result.push(item.as_f64().unwrap().to_string());
            continue;
        }

        if item.is_string() {
            result.push(item.as_str().unwrap().to_string());
            continue;
        }

        panic!("Only number and string are supported as an item of Array");
    }

    result
}

fn eval_as_tera_template(template_string: &str, multiple_line: bool) -> anyhow::Result<String> {
    let context = tera::Context::new();
    if !multiple_line {
        return Ok(tera::Tera::one_off(template_string, &context, true)?);
    }

    // Tera's {%- and -%} trim whitespace, including the newline in a shell
    // continuation. Keep boundaries opaque until the whole template has
    // rendered so setup directives can still define variables across options.
    // A NUL cannot occur in a shell argument.
    let template = template_string.replace(CONTINUATION, "\0");
    let output = tera::Tera::one_off(&template, &context, true)?;
    Ok(output
        .split('\0')
        .filter(|arg| !arg.trim().is_empty())
        .collect::<Vec<_>>()
        .join(CONTINUATION))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_args_string_with_long_keys() {
        let config = json!({"key1": 1, "key2": "udon"});
        assert_eq!(generate_args_string(&config, false), "--key1 1 --key2 udon");
    }

    #[test]
    fn generate_args_string_with_short_keys() {
        let config = json!({"a": 1, "b": "udon"});
        assert_eq!(generate_args_string(&config, false), "-a 1 -b udon");
    }

    #[test]
    fn multiple_line_separates_options_without_a_trailing_backslash() {
        let config = json!({"a": 1, "b": 2, "c": 3});
        assert_eq!(
            generate_args_string(&config, true),
            "-a 1 \\\n-b 2 \\\n-c 3"
        );
    }

    #[test]
    fn multiple_line_keeps_each_value_with_its_option() {
        let config = json!({
            "_input": "file --name",
            "group": {"items": [1, 2], "verbose": null},
            "empty": {},
            "n": -3,
            "_ignored": null
        });
        assert_eq!(
            generate_args_string(&config, true),
            "file --name \\\n--group.items 1 2 \\\n--group.verbose \\\n-n -3"
        );
    }

    #[test]
    fn multiple_line_skips_empty_arguments_and_preserves_default_spacing() {
        let config = json!({"empty": {}, "_input": {"path": "file"}, "flag": null, "_end": " "});
        assert_eq!(generate_args_string(&config, false), " file --flag");
        assert_eq!(generate_args_string(&config, true), "file \\\n--flag");
    }

    #[test]
    fn multiple_line_omits_empty_template_directives() {
        let config = json!({"_setup": "{% set n = 42 %}", "a": "{{ n }}", "b": 2});
        let raw_string = generate_args_string(&config, true);
        assert_eq!(
            eval_as_tera_template(&raw_string, true).unwrap(),
            "-a 42 \\\n-b 2"
        );
    }

    #[test]
    fn multiple_line_preserves_boundaries_around_trimmed_tera_directives() {
        let config = json!({"a": 1, "_setup": "{%- set n = 2 -%}", "b": "{{ n }}"});
        let raw = generate_args_string(&config, true);
        assert_eq!(
            eval_as_tera_template(&raw, true).unwrap(),
            format!("-a 1{CONTINUATION}-b 2")
        );
    }

    #[test]
    fn generate_args_string_with_array() {
        let config = json!({"key1": 1, "b": "udon", "key3": [1,2,3]});
        assert_eq!(
            generate_args_string(&config, false),
            "--key1 1 -b udon --key3 1 2 3"
        );
    }

    #[test]
    fn generate_args_string_with_string_value() {
        let config = json!("soba");
        assert_eq!(generate_args_string(&config, false), "soba");
    }

    #[test]
    fn generate_args_string_with_array_value() {
        let config = json!([1, 2, 3]);
        assert_eq!(generate_args_string(&config, false), "1 2 3");
    }

    #[test]
    fn generate_args_string_without_key() {
        let config = json!({"_skipped_key":1, "not_skipped_key": 2});
        assert_eq!(
            generate_args_string(&config, false),
            "1 --not_skipped_key 2"
        );
    }

    #[test]
    fn generate_args_string_with_nested_object() {
        let config = json!({"key1":1, "key2": 2, "key3": { "k1": 3, "k2": 4, "k3": { "k4": 5 } }});
        assert_eq!(
            generate_args_string(&config, false),
            "--key1 1 --key2 2 --key3.k1 3 --key3.k2 4 --key3.k3.k4 5"
        );
    }

    #[test]
    #[should_panic]
    fn generate_args_string_with_nested_array() {
        let config = json!({"key1": 1, "b": "udon", "key3": [1,2,3, [4]]});
        generate_args_string(&config, false);
    }

    #[test]
    fn eval_as_a_tera_template() {
        let config = json!({"key1": "{% set my_var = [1, 2, 3, 4] %}{% for i in my_var %}{{i}} {% endfor %}"});
        let raw_string = generate_args_string(&config, false);
        assert_eq!(
            eval_as_tera_template(&raw_string, false).unwrap(),
            "--key1 1 2 3 4 "
        );
    }

    #[test]
    #[should_panic]
    fn eval_as_an_invalid_tera_template() {
        let config = json!({"key1": "{% set my_var = [1, 2, 3, 4] %}{% for i in my_var %}{{i}} {% endfor %"});
        let raw_string = generate_args_string(&config, false);
        assert_eq!(
            eval_as_tera_template(&raw_string, false).unwrap(),
            "--key1 1 2 3 4 "
        );
    }
}
