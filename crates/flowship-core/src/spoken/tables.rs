//! What the spoken form looks up: units, abbreviations, acronyms, file
//! endings and the rest. Data only; the rules that use it are in `say.rs`.

/// Units after a number: as written, one, several.
const UNITS: &[(&str, &str, &str)] = &[
    ("km", "kilometer", "kilometers"),
    ("m", "meter", "meters"),
    ("cm", "centimeter", "centimeters"),
    ("mm", "millimeter", "millimeters"),
    ("\u{b5}m", "micrometer", "micrometers"),
    ("\u{3bc}m", "micrometer", "micrometers"),
    ("nm", "nanometer", "nanometers"),
    ("mi", "mile", "miles"),
    ("ft", "foot", "feet"),
    ("yd", "yard", "yards"),
    ("kg", "kilogram", "kilograms"),
    ("g", "gram", "grams"),
    ("mg", "milligram", "milligrams"),
    ("\u{b5}g", "microgram", "micrograms"),
    ("lb", "pound", "pounds"),
    ("lbs", "pound", "pounds"),
    ("oz", "ounce", "ounces"),
    ("L", "liter", "liters"),
    ("mL", "milliliter", "milliliters"),
    ("ml", "milliliter", "milliliters"),
    ("gal", "gallon", "gallons"),
    ("tbsp", "tablespoon", "tablespoons"),
    ("tsp", "teaspoon", "teaspoons"),
    ("s", "second", "seconds"),
    ("sec", "second", "seconds"),
    ("secs", "second", "seconds"),
    ("ms", "millisecond", "milliseconds"),
    ("\u{b5}s", "microsecond", "microseconds"),
    ("ns", "nanosecond", "nanoseconds"),
    ("min", "minute", "minutes"),
    ("mins", "minute", "minutes"),
    ("h", "hour", "hours"),
    ("hr", "hour", "hours"),
    ("hrs", "hour", "hours"),
    ("yr", "year", "years"),
    ("yrs", "year", "years"),
    ("Hz", "hertz", "hertz"),
    ("kHz", "kilohertz", "kilohertz"),
    ("MHz", "megahertz", "megahertz"),
    ("GHz", "gigahertz", "gigahertz"),
    ("KB", "kilobyte", "kilobytes"),
    ("kB", "kilobyte", "kilobytes"),
    ("MB", "megabyte", "megabytes"),
    ("GB", "gigabyte", "gigabytes"),
    ("TB", "terabyte", "terabytes"),
    ("PB", "petabyte", "petabytes"),
    ("GiB", "gibibyte", "gibibytes"),
    ("MiB", "mebibyte", "mebibytes"),
    ("kbps", "kilobit per second", "kilobits per second"),
    ("Mbps", "megabit per second", "megabits per second"),
    ("Gbps", "gigabit per second", "gigabits per second"),
    ("W", "watt", "watts"),
    ("kW", "kilowatt", "kilowatts"),
    ("MW", "megawatt", "megawatts"),
    ("kWh", "kilowatt hour", "kilowatt hours"),
    ("V", "volt", "volts"),
    ("mV", "millivolt", "millivolts"),
    ("mA", "milliamp", "milliamps"),
    ("mAh", "milliamp hour", "milliamp hours"),
    ("\u{3a9}", "ohm", "ohms"),
    ("J", "joule", "joules"),
    ("kJ", "kilojoule", "kilojoules"),
    ("cal", "calorie", "calories"),
    ("kcal", "kilocalorie", "kilocalories"),
    ("N", "newton", "newtons"),
    ("Pa", "pascal", "pascals"),
    ("kPa", "kilopascal", "kilopascals"),
    ("atm", "atmosphere", "atmospheres"),
    ("mol", "mole", "moles"),
    ("dB", "decibel", "decibels"),
    ("px", "pixel", "pixels"),
    ("pt", "point", "points"),
    ("fps", "frame per second", "frames per second"),
    ("rpm", "R P M", "R P M"),
    ("mph", "mile per hour", "miles per hour"),
    ("ppm", "part per million", "parts per million"),
    ("ha", "hectare", "hectares"),
];

/// A unit's name for one or for several. "in" counts only where the caller knows it is a unit.
pub fn unit(text: &str, one: bool) -> Option<String> {
    let pick = |s: &str, p: &str| (if one { s } else { p }).to_string();
    if let Some((_, s, p)) = UNITS.iter().find(|(u, ..)| *u == text) {
        return Some(pick(s, p));
    }
    // "km/h", "m/s^2", "mg/dL".
    if let Some((top, bottom)) = text.split_once('/') {
        return Some(format!("{} per {}", unit(top, one)?, unit(bottom, true)?));
    }
    for (power, word) in [("^2", "square"), ("\u{b2}", "square"), ("^3", "cubic"), ("\u{b3}", "cubic")] {
        if let Some(base) = text.strip_suffix(power) {
            // A time is squared after its name: "per second squared".
            return match base {
                "s" => Some(format!("{} {}", pick("second", "seconds"), if word == "square" { "squared" } else { "cubed" })),
                _ => Some(format!("{word} {}", unit(base, one)?)),
            };
        }
    }
    None
}

/// Short forms written with a period that is part of them, and whether they
/// can also close a sentence.
pub const ABBREVIATIONS: &[(&str, &str, bool)] = &[
    ("Mr.", "Mister", false),
    ("Mrs.", "Missus", false),
    ("Ms.", "Miz", false),
    ("Prof.", "Professor", false),
    ("Rev.", "Reverend", false),
    ("Sgt.", "Sergeant", false),
    ("Capt.", "Captain", false),
    ("Lt.", "Lieutenant", false),
    ("Col.", "Colonel", false),
    ("Gen.", "General", false),
    ("Gov.", "Governor", false),
    ("Sen.", "Senator", false),
    ("Rep.", "Representative", false),
    ("Pres.", "President", false),
    ("Mt.", "Mount", false),
    ("Ft.", "Fort", false),
    ("e.g.", "for example,", false),
    ("i.e.", "that is,", false),
    ("cf.", "compare", false),
    ("vs.", "versus", false),
    ("approx.", "approximately", false),
    ("dept.", "department", true),
    ("Dept.", "Department", true),
    ("Jr.", "Junior", true),
    ("Sr.", "Senior", true),
    ("Inc.", "Incorporated", true),
    ("Ltd.", "Limited", true),
    ("Corp.", "Corporation", true),
    ("Co.", "Company", true),
    ("Ave.", "Avenue", true),
    ("Blvd.", "Boulevard", true),
    ("Rd.", "Road", true),
    ("etc.", "et cetera", true),
    ("misc.", "miscellaneous", false),
    ("a.m.", "A M", true),
    ("p.m.", "P M", true),
    ("A.M.", "A M", true),
    ("P.M.", "P M", true),
    ("U.S.", "U S", true),
    ("U.K.", "U K", true),
    ("U.S.A.", "U S A", true),
    ("D.C.", "D C", true),
    ("Ph.D.", "P H D", true),
    ("M.D.", "M D", true),
    ("B.A.", "B A", true),
    ("B.S.", "B S", true),
    ("a.k.a.", "also known as", false),
    ("R.S.V.P.", "R S V P", true),
];

/// Short forms that stand only before a number: "Fig. 3", "p. 12", "No. 5".
pub const BEFORE_NUMBERS: &[(&str, &str)] = &[
    ("No.", "number"),
    ("no.", "number"),
    ("Nos.", "numbers"),
    ("Fig.", "figure"),
    ("fig.", "figure"),
    ("Figs.", "figures"),
    ("Eq.", "equation"),
    ("eq.", "equation"),
    ("Ch.", "chapter"),
    ("ch.", "chapter"),
    ("Sec.", "section"),
    ("sec.", "section"),
    ("Vol.", "volume"),
    ("vol.", "volume"),
    ("p.", "page"),
    ("pp.", "pages"),
    ("pg.", "page"),
    ("c.", "circa"),
    ("ca.", "circa"),
];

/// Whole words said differently from how they are written, with no period in them.
pub const WORDS: &[(&str, &str)] = &[
    ("w/", "with"),
    ("w/o", "without"),
    ("b/c", "because"),
    ("c/o", "care of"),
    ("s/he", "she or he"),
    ("he/she", "he or she"),
    ("she/he", "she or he"),
    ("his/her", "his or her"),
    ("him/her", "him or her"),
    ("yes/no", "yes or no"),
    ("and/or", "and or"),
    ("I/O", "I O"),
    ("i/o", "I O"),
    ("n/a", "not applicable"),
    ("N/A", "not applicable"),
    ("vs", "versus"),
    ("etc", "et cetera"),
    ("aka", "also known as"),
    ("ok", "okay"),
    ("OK", "okay"),
    ("Cmd", "command"),
    ("cmd", "command"),
    ("Ctrl", "control"),
    ("ctrl", "control"),
    ("Esc", "escape"),
    ("esc", "escape"),
    ("PgUp", "page up"),
    ("PgDn", "page down"),
    ("SQL", "sequel"),
    ("sql", "sequel"),
    ("MySQL", "my sequel"),
    ("NoSQL", "no sequel"),
    ("SQLite", "sequel light"),
    ("PostgreSQL", "postgres"),
    ("OAuth", "oh auth"),
    ("SaaS", "sass"),
    ("LaTeX", "lay tech"),
    ("IEEE", "I triple E"),
    ("JPEG", "jay peg"),
    ("JPEGs", "jay pegs"),
    ("GUI", "gooey"),
    ("iOS", "I O S"),
    ("iPadOS", "iPad O S"),
    ("macOS", "mac O S"),
    ("tvOS", "T V O S"),
    ("watchOS", "watch O S"),
    ("src", "source"),
    ("pH", "P H"),
    ("mRNA", "M R N A"),
    ("tRNA", "T R N A"),
    ("rRNA", "R R N A"),
    ("k8s", "kubernetes"),
    ("C++", "C plus plus"),
    ("C#", "C sharp"),
    ("F#", "F sharp"),
    (".NET", "dot net"),
    ("R&D", "R and D"),
    ("Q&A", "Q and A"),
    ("24/7", "twenty four seven"),
    ("9/11", "nine eleven"),
    ("TL;DR", "T L D R"),
];

/// Capitals said as a word, not letter by letter.
pub const SAID_ACRONYMS: &[&str] = &[
    "NASA",
    "NATO",
    "RAM",
    "ROM",
    "AIDS",
    "OPEC",
    "FIFA",
    "UNICEF",
    "UNESCO",
    "SCUBA",
    "LASER",
    "RADAR",
    "SONAR",
    "GIF",
    "PIN",
    "SIM",
    "LAN",
    "WAN",
    "CAPTCHA",
    "YAML",
    "JSON",
    "CRUD",
    "ASCII",
    "BIOS",
    "DOS",
    "PEMDAS",
    "SOHCAHTOA",
    "BLAS",
    "CUDA",
    "SWAT",
    "NAFTA",
    "OSHA",
    "FEMA",
    "NOAA",
    "POTUS",
    "COVID",
    "ZIP",
    "GAN",
    "BERT",
    "REST",
    "SOAP",
    "AJAX",
    "NASDAQ",
    "PETA",
    "SPAM",
    "LEGO",
    "IKEA",
    "VISA",
];

/// Ordinary words people put in capitals to stress them.
pub const STRESSED: &[&str] = &[
    "A", "I", "ALL", "ALWAYS", "AND", "ANY", "ARE", "AS", "AT", "BE", "BEFORE", "BIG", "BUT", "BY", "CAN", "DO", "DONE", "EACH", "EDIT", "EVERY", "FOR", "FREE", "FROM", "FULL", "GO", "HAS", "HE",
    "IF", "IN", "IS", "IT", "JUST", "LAST", "LOW", "MAX", "MAY", "ME", "MIN", "MUST", "MY", "NEVER", "NEW", "NEXT", "NO", "NOT", "NOTE", "NOW", "OF", "OFF", "OLD", "ON", "ONE", "ONLY", "OPEN", "OR",
    "OUT", "READ", "RUN", "SAVE", "SEE", "SHE", "SO", "STOP", "THAT", "THE", "THEY", "THIS", "TO", "TODO", "TOP", "TWO", "UP", "VERY", "WE", "WHEN", "WHO", "WILL", "WITH", "YES", "YOU", "YOUR",
];

/// Lowercase words that are still spelled out.
pub const LOWER_SPELLED: &[&str] = &[
    "api", "apis", "url", "urls", "html", "css", "npm", "ssh", "usb", "pdf", "pdfs", "cpu", "gpu", "cli", "sdk", "xml", "csv", "http", "https", "ftp", "ui", "ux", "ip", "dns", "tcp", "vpn", "jwt",
    "svg", "png", "gps", "rgb", "ascii", "llm", "llms", "ide", "pr", "prs", "os",
];

/// File endings: as written, and how they are said after "dot".
pub const FILE_ENDINGS: &[(&str, &str)] = &[
    ("txt", "T X T"),
    ("md", "M D"),
    ("pdf", "P D F"),
    ("js", "J S"),
    ("jsx", "J S X"),
    ("mjs", "M J S"),
    ("ts", "T S"),
    ("tsx", "T S X"),
    ("json", "jason"),
    ("py", "P Y"),
    ("rs", "R S"),
    ("rb", "R B"),
    ("go", "go"),
    ("sh", "S H"),
    ("c", "C"),
    ("h", "H"),
    ("cpp", "C P P"),
    ("html", "H T M L"),
    ("htm", "H T M"),
    ("css", "C S S"),
    ("csv", "C S V"),
    ("tsv", "T S V"),
    ("xml", "X M L"),
    ("yml", "yammel"),
    ("yaml", "yammel"),
    ("toml", "toml"),
    ("lock", "lock"),
    ("log", "log"),
    ("swift", "swift"),
    ("java", "java"),
    ("png", "P N G"),
    ("jpg", "J P G"),
    ("jpeg", "jay peg"),
    ("gif", "gif"),
    ("svg", "S V G"),
    ("heic", "H E I C"),
    ("mp3", "M P three"),
    ("mp4", "M P four"),
    ("mov", "mov"),
    ("wav", "wave"),
    ("zip", "zip"),
    ("gz", "G Z"),
    ("tar", "tar"),
    ("dmg", "D M G"),
    ("pkg", "package"),
    ("exe", "E X E"),
    ("doc", "doc"),
    ("docx", "doc X"),
    ("xls", "X L S"),
    ("xlsx", "X L S X"),
    ("ppt", "P P T"),
    ("pptx", "P P T X"),
    ("env", "env"),
    ("sql", "sequel"),
    ("db", "D B"),
    ("gguf", "G G U F"),
];

/// Site endings, and how they are said after "dot".
pub const SITE_ENDINGS: &[(&str, &str)] = &[
    ("com", "com"),
    ("org", "org"),
    ("net", "net"),
    ("edu", "E D U"),
    ("gov", "gov"),
    ("io", "I O"),
    ("ai", "A I"),
    ("dev", "dev"),
    ("app", "app"),
    ("co", "co"),
    ("uk", "U K"),
    ("us", "U S"),
    ("ca", "C A"),
    ("de", "D E"),
    ("fr", "F R"),
    ("eu", "E U"),
    ("me", "me"),
    ("tv", "T V"),
    ("info", "info"),
    ("xyz", "X Y Z"),
    ("sh", "S H"),
    ("tech", "tech"),
    ("site", "site"),
    ("cloud", "cloud"),
];

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// The month a word names, whole or short ("Dec", "Sept."), counted from 0.
pub fn month(word: &str) -> Option<usize> {
    let w = word.trim_end_matches('.');
    if w == "Sept" {
        return Some(8);
    }
    MONTHS.iter().position(|m| *m == w || (w.len() == 3 && m.starts_with(w) && w.starts_with(|c: char| c.is_uppercase())))
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// "Tue." as Tuesday. Without the period only the short forms that are not words.
pub fn day(word: &str) -> Option<&'static str> {
    let short = word.strip_suffix('.');
    let w = short.unwrap_or(word);
    let full = DAYS.iter().find(|d| w.len() >= 3 && w.len() <= 5 && d.starts_with(w) && w.starts_with(|c: char| c.is_uppercase()))?;
    (short.is_some() || !matches!(w, "Mon" | "Sat" | "Sun")).then_some(*full)
}

/// Names of rulers and popes, whose number is an ordinal: "Henry VIII".
pub const RULERS: &[&str] = &[
    "Alexander",
    "Benedict",
    "Catherine",
    "Charles",
    "Edward",
    "Elizabeth",
    "Francis",
    "Frederick",
    "George",
    "Gregory",
    "Henry",
    "Innocent",
    "Ivan",
    "James",
    "Leo",
    "Louis",
    "Mary",
    "Napoleon",
    "Nicholas",
    "Paul",
    "Peter",
    "Philip",
    "Pius",
    "Ramses",
    "Richard",
    "Urban",
    "Victoria",
    "Wilhelm",
    "William",
];

/// Words whose Roman numeral is a plain number, even a single letter: "Part V".
pub const NUMBERED: &[&str] =
    &["Act", "Appendix", "Article", "Book", "Chapter", "Class", "Episode", "Group", "Level", "Part", "Period", "Phase", "Section", "Stage", "Tier", "Title", "Type", "Unit", "Volume", "War"];

/// Names after which "3.12" is a version, "three point twelve".
pub const VERSIONED: &[&str] = &[
    "version",
    "Version",
    "Python",
    "Node",
    "Java",
    "iOS",
    "iPadOS",
    "macOS",
    "Swift",
    "Xcode",
    "Ruby",
    "Go",
    "PHP",
    "Rust",
    "React",
    "TypeScript",
    "Android",
    "Chrome",
    "Safari",
    "Ubuntu",
    "Postgres",
];

/// Modifier keys by word and by sign.
pub fn modifier(text: &str) -> Option<&'static str> {
    Some(match text.to_ascii_lowercase().as_str() {
        "cmd" | "command" | "\u{2318}" => "command",
        "ctrl" | "control" | "\u{2303}" => "control",
        "opt" | "option" | "\u{2325}" => "option",
        "alt" => "alt",
        "shift" | "\u{21e7}" => "shift",
        "fn" => "function",
        "win" => "windows",
        _ => return None,
    })
}

/// A key on its own in a shortcut: "S", "4", "Esc", an arrow.
pub fn key(text: &str) -> Option<String> {
    Some(
        match text {
            "\u{2191}" => "up arrow",
            "\u{2193}" => "down arrow",
            "\u{2190}" => "left arrow",
            "\u{2192}" => "right arrow",
            "\u{21a9}" | "\u{23ce}" | "Enter" | "enter" => "enter",
            "Return" | "return" => "return",
            "\u{232b}" | "Backspace" | "backspace" => "backspace",
            "Esc" | "esc" | "Escape" | "escape" => "escape",
            "Del" | "del" | "Delete" | "delete" => "delete",
            "Tab" | "tab" | "\u{21e5}" => "tab",
            "Space" | "space" => "space",
            "," => "comma",
            "." => "period",
            "/" => "slash",
            "?" => "question mark",
            "`" => "backtick",
            "[" => "left bracket",
            "]" => "right bracket",
            "=" => "equals",
            "-" => "minus",
            _ => {
                let mut chars = text.chars();
                return match (chars.next(), chars.as_str()) {
                    (Some(c), "") if c.is_ascii_alphabetic() => Some(c.to_ascii_uppercase().to_string()),
                    (Some('F' | 'f'), n) if n.len() <= 2 && n.parse::<u64>().is_ok_and(|n| (1..=24).contains(&n)) => Some(format!("F {}", super::numbers::cardinal(n.parse().ok()?))),
                    _ if text.len() <= 2 => text.parse().ok().map(super::numbers::cardinal),
                    _ => None,
                };
            }
        }
        .to_string(),
    )
}

/// The chemical elements.
pub const ELEMENTS: &[&str] = &[
    "H", "He", "Li", "Be", "B", "C", "N", "O", "F", "Ne", "Na", "Mg", "Al", "Si", "P", "S", "Cl", "Ar", "K", "Ca", "Sc", "Ti", "V", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn", "Ga", "Ge", "As", "Se",
    "Br", "Kr", "Rb", "Sr", "Y", "Zr", "Nb", "Mo", "Tc", "Ru", "Rh", "Pd", "Ag", "Cd", "In", "Sn", "Sb", "Te", "I", "Xe", "Cs", "Ba", "La", "Ce", "Hf", "Ta", "W", "Re", "Os", "Ir", "Pt", "Au", "Hg",
    "Tl", "Pb", "Bi", "Po", "At", "Rn", "Fr", "Ra", "Ac", "Th", "Pa", "U", "Np", "Pu",
];

/// Formulas with no number or charge in them, which would otherwise look like a name.
pub const PLAIN_FORMULAS: &[&str] = &["NaCl", "HCl", "NaOH", "KOH", "KCl", "KBr", "NaF", "NaBr", "HBr", "AgCl", "CaO", "MgO", "FeO", "CuO", "ZnO", "HCN", "LiCl", "LiOH"];

/// Ions written with no number: a sign after anything else is a grade or a dash.
pub const PLAIN_IONS: &[&str] = &["H", "Li", "Na", "K", "Rb", "Cs", "Ag", "Cu", "F", "Cl", "Br", "OH", "CN"];

/// Greek letters by name.
pub fn greek(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{3b1}' => "alpha",
        '\u{3b2}' => "beta",
        '\u{3b3}' | '\u{393}' => "gamma",
        '\u{3b4}' | '\u{394}' | '\u{2206}' => "delta",
        '\u{3b5}' => "epsilon",
        '\u{3b6}' => "zeta",
        '\u{3b7}' => "eta",
        '\u{3b8}' | '\u{398}' => "theta",
        '\u{3ba}' => "kappa",
        '\u{3bb}' | '\u{39b}' => "lambda",
        '\u{3bc}' | '\u{b5}' => "mu",
        '\u{3bd}' => "nu",
        '\u{3be}' => "xi",
        '\u{3c0}' | '\u{3a0}' => "pi",
        '\u{3c1}' => "rho",
        '\u{3c3}' => "sigma",
        '\u{3c4}' => "tau",
        '\u{3c6}' | '\u{3a6}' | '\u{3d5}' => "phi",
        '\u{3c7}' => "chi",
        '\u{3c8}' | '\u{3a8}' => "psi",
        '\u{3c9}' | '\u{3a9}' => "omega",
        _ => return None,
    })
}

/// Functions written before their argument.
pub fn function(name: &str) -> Option<&'static str> {
    Some(match name {
        "sin" => "sine",
        "cos" => "cosine",
        "tan" => "tangent",
        "sec" => "secant",
        "csc" => "cosecant",
        "cot" => "cotangent",
        "log" => "log",
        "ln" => "natural log",
        "exp" => "the exponential",
        "lim" => "the limit",
        "max" => "the max",
        "min" => "the min",
        "abs" => "the absolute value",
        "sqrt" => "the square root",
        _ => return None,
    })
}
