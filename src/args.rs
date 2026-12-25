// The command line's options, the same for the terminal and the window.

/// The options followed by a value (the window's on the second line).
const VALUED: &[&str] = &[
    "--cols", "--rows", "--store", //
    "--size", "--shot", "--frames", "--do", "--cam",
];

pub struct Args {
    all: Vec<String>,
    /// the first word that is neither an option nor an option's value; "globe" without one
    pub scene: String,
}

impl Args {
    pub fn new(all: Vec<String>) -> Args {
        let value = |i: usize| i > 0 && VALUED.contains(&all[i - 1].as_str());
        let scene = (0..all.len()).find(|&i| !all[i].starts_with("--") && !value(i)).map_or_else(|| "globe".into(), |i| all[i].clone());
        Args { all, scene }
    }
    pub fn opt(&self, name: &str) -> Option<String> {
        self.all.iter().position(|a| a == name).and_then(|i| self.all.get(i + 1)).cloned()
    }
    pub fn flag(&self, name: &str) -> bool {
        self.all.iter().any(|a| a == name)
    }
}

#[cfg(test)]
mod tests {
    use super::Args;

    fn args(s: &str) -> Args {
        Args::new(s.split_whitespace().map(String::from).collect())
    }

    #[test]
    fn the_scene_is_the_word_that_is_no_option_s_value() {
        assert_eq!(args("").scene, "globe");
        assert_eq!(args("--desk").scene, "globe");
        assert_eq!(args("--desk bridge").scene, "bridge");
        assert_eq!(args("bridge --desk").scene, "bridge");
        let a = args("--desk --size 640x480 --store dir bridge");
        assert_eq!((a.scene.as_str(), a.opt("--size").as_deref(), a.flag("--desk")), ("bridge", Some("640x480"), true));
        assert_eq!(a.opt("--shot"), None);
    }
}
