// Built-in sky shaders, compiled into the binary so a copied binary still has skies.
// Search order at run time: VAANAM_SHADERS folder (if set), then these texts.

macro_rules! builtin_shader {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vaanam/shaders/",
            $name,
            ".frag"
        ))
    };
}

pub fn builtin(name: &str) -> Option<&'static str> {
    match name {
        "abyss" => Some(builtin_shader!("abyss")),
        "aurora" => Some(builtin_shader!("aurora")),
        "ember" => Some(builtin_shader!("ember")),
        "horizon" => Some(builtin_shader!("horizon")),
        "kolam" => Some(builtin_shader!("kolam")),
        "mecha" => Some(builtin_shader!("mecha")),
        "monsoon" => Some(builtin_shader!("monsoon")),
        "nebula" => Some(builtin_shader!("nebula")),
        "post" => Some(builtin_shader!("post")),
        "singularity" => Some(builtin_shader!("singularity")),
        "sky" => Some(builtin_shader!("sky")),
        "ursid" => Some(builtin_shader!("ursid")),
        "void" => Some(builtin_shader!("void")),
        "karthigai" => Some(builtin_shader!("karthigai")),
        "kurinji" => Some(builtin_shader!("kurinji")),
        "mullai" => Some(builtin_shader!("mullai")),
        "marutham" => Some(builtin_shader!("marutham")),
        "neithal" => Some(builtin_shader!("neithal")),
        "paalai" => Some(builtin_shader!("paalai")),
        "margazhi" => Some(builtin_shader!("margazhi")),
        "koodal" => Some(builtin_shader!("koodal")),
        "vizha" => Some(builtin_shader!("vizha")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes;

    #[test]
    fn every_theme_shader_is_builtin_and_not_empty() {
        for theme_name in themes::ORDER {
            let shader = themes::get(theme_name).shader;
            let text = builtin(shader);
            assert!(
                text.map(|t| !t.trim().is_empty()).unwrap_or(false),
                "missing or empty built-in shader for theme {} (shader {})",
                theme_name,
                shader
            );
        }
    }

    #[test]
    fn post_is_builtin_and_not_empty() {
        let text = builtin("post");
        assert!(
            text.map(|t| !t.trim().is_empty()).unwrap_or(false),
            "missing or empty built-in post shader"
        );
    }
}
