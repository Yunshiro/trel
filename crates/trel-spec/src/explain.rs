//! Human-readable explanations for every diagnostic code, queryable with `trel explain <code>`.

#[derive(Clone, Copy)]
pub struct RuleDoc {
    pub code: &'static str,
    pub title: &'static str,
    pub cause: &'static str,
    pub fix: &'static str,
    pub example: &'static str,
}

pub fn explain(code: &str) -> Option<RuleDoc> {
    RULES.iter().find(|r| r.code == code).cloned()
}

impl RuleDoc {
    /// Whether this rule documents a diagnostic code (all entries do).
    pub fn docs_hint(&self) -> bool {
        !self.code.is_empty()
    }
}

pub fn all_codes() -> &'static [RuleDoc] {
    RULES
}

pub static RULES: &[RuleDoc] = &[
    RuleDoc {
        code: "TREL-SPEC-0001",
        title: "Invalid TOML",
        cause: "app.toml could not be parsed as TOML.",
        fix: "Fix the syntax error reported in the message (check quotes, brackets and table headers).",
        example: "schema = 1\n[app]\nname = \"Tasks\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0002",
        title: "Spec file not readable",
        cause: "app.toml is missing or cannot be read.",
        fix: "Run the command from the project root or pass `--project <dir>`. Create a project with `trel new <name>`.",
        example: "trel check --project examples/tasks",
    },
    RuleDoc {
        code: "TREL-SPEC-0003",
        title: "Unsupported schema version",
        cause: "The `schema` field is missing or not the version this toolchain supports.",
        fix: "Set `schema = 1` at the top of app.toml.",
        example: "schema = 1",
    },
    RuleDoc {
        code: "TREL-SPEC-0010",
        title: "Missing required key or empty value",
        cause: "A key required by the spec shape is absent or empty.",
        fix: "Add the key at the location shown. See `expected` for the shape that was required.",
        example: "[app]\nname = \"Tasks\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0011",
        title: "Unknown key",
        cause: "A key is not part of the spec schema at this location. The spec only accepts declared facts.",
        fix: "Rename or remove the key. Conditions, expressions and style values are not allowed in app.toml; put logic in rules.rs.",
        example: "# wrong: visible = \"state.show_done\"\n# right: write a Rust hook `rules::visible` and wire it from code",
    },
    RuleDoc {
        code: "TREL-SPEC-0012",
        title: "Wrong value type",
        cause: "A key has a value of the wrong TOML type.",
        fix: "Use the type named in `expected`.",
        example: "sortable = [\"title\", \"priority\"]",
    },
    RuleDoc {
        code: "TREL-SPEC-0013",
        title: "Invalid theme path or theme file",
        cause: "`app.theme` must be either a built-in theme name (`light`, `geist-light`, `dark`, `geist-dark`, `shadcn-zinc`) or a project-relative `.toml` path inside the project directory (no absolute paths, drive/scheme prefixes, backslashes or `..`), and the referenced theme file must be readable and valid (all required tokens present unless `extends = \"light\"`, valid hex colors/effects, integer radius/space/motion values, no unknown keys, and `[dark.*]`, `[css]`, `[token.*]` and `[component.*]` entries must use known keys and safe values that cannot load remote/local resources). `trel preview --theme-file` follows the same project-relative path rules.",
        fix: "Set `theme` to a built-in name such as `shadcn-zinc` or a relative `.toml` path inside the project such as `design/tokens.toml`, make the file readable and valid, or remove `theme` to use the built-in light/dark tokens. Run `trel check` to see the failing token pointer and `trel catalog theme` for the schema.",
        example: "[app]\nname = \"Tasks\"\ntheme = \"design/tokens.toml\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0014",
        title: "Invalid or unsupported store",
        cause: "`app.store` must be `memory` (default) or `sqlite`. With `store = \"sqlite\"`, optional `app.store_path` must be a project-relative `.sqlite3`, `.sqlite` or `.db` path inside the project directory (no absolute paths, drive/scheme prefixes, backslashes, `.`/`..` components or symlink escapes); `store_path` is rejected for the memory store. The `TREL_STORE_PATH` environment variable can override the SQLite path at runtime.",
        fix: "Set `store = \"memory\"` (or remove `store`) for in-memory state, or set `store = \"sqlite\"` with an optional safe relative `store_path` such as `data/tasks.sqlite3` (default `.trel/store.sqlite3`).",
        example: "[app]\nname = \"Tasks\"\nstore = \"sqlite\"\nstore_path = \"data/tasks.sqlite3\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0020",
        title: "Unknown enum",
        cause: "A field type references an enum that is not declared under [enums.<Name>].",
        fix: "Declare the enum or fix the type spelling.",
        example: "[enums.Priority]\nvariants = [\"Low\", \"Normal\", \"High\"]",
    },
    RuleDoc {
        code: "TREL-SPEC-0021",
        title: "Invalid identifier",
        cause: "A type, enum, screen, dialog or field name is not a valid Rust identifier of the expected case.",
        fix: "Use UpperCamelCase for types/enums/screens/dialogs and snake_case for fields.",
        example: "[types.Task]\ndue_date = \"Date?\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0030",
        title: "Invalid field type",
        cause: "A record field type is not in the supported type grammar.",
        fix: "Use Uuid, Bool, Date, Text, Text(min..=max), Text(min..), Text(..=max), an enum name, optionally suffixed with `?`.",
        example: "title = \"Text(1..=80)\"\ndue = \"Date?\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0040",
        title: "Invalid enum definition",
        cause: "An enum has no variants, an invalid variant name, or a duplicate variant.",
        fix: "Declare at least one unique UpperCamelCase variant.",
        example: "[enums.Priority]\nvariants = [\"Low\", \"Normal\", \"High\"]",
    },
    RuleDoc {
        code: "TREL-SPEC-0100",
        title: "Record needs an `id` field of type Uuid",
        cause: "Every record type must have a stable primary key named `id` with type `Uuid`.",
        fix: "Add `id = \"Uuid\"` to the record.",
        example: "[types.Task]\nid = \"Uuid\"\ntitle = \"Text(1..=80)\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0101",
        title: "Unknown record type",
        cause: "`records` references a type that is not declared under [types].",
        fix: "Declare the record or fix the spelling.",
        example: "[screens.Tasks]\nrecords = \"Task\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0110",
        title: "Invalid or duplicate route",
        cause: "A screen route must start with `/` and be unique.",
        fix: "Use a unique absolute path.",
        example: "route = \"/tasks\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0120",
        title: "Unsupported pattern",
        cause: "The pattern is not supported by this build. MVP supports `table` screens and `form` dialogs.",
        fix: "Use `pattern = \"table\"` for screens and `pattern = \"form\"` for dialogs.",
        example: "[screens.Tasks]\npattern = \"table\"\n\n[dialogs.TaskForm]\npattern = \"form\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0121",
        title: "Missing pattern table",
        cause: "A screen declares `pattern = \"table\"` but [patterns.<Screen>.table] is missing.",
        fix: "Add the pattern table with at least `columns`.",
        example: "[patterns.Tasks.table]\ncolumns = [\"done\", \"title\"]",
    },
    RuleDoc {
        code: "TREL-SPEC-0142",
        title: "Unknown column in table columns",
        cause: "A table column does not exist on the screen's record type.",
        fix: "Use one of the record fields listed in `expected`.",
        example: "columns = [\"done\", \"title\", \"priority\", \"due\"]",
    },
    RuleDoc {
        code: "TREL-SPEC-0143",
        title: "Column not valid for sortable/filterable",
        cause: "A sortable or filterable column is not a table column or has an incompatible type. Sortable accepts Text, Enum and Date; filterable accepts Bool and Enum.",
        fix: "Remove the column from the option or change the column type.",
        example: "sortable = [\"title\", \"priority\", \"due\"]\nfilterable = [\"done\", \"priority\"]",
    },
    RuleDoc {
        code: "TREL-SPEC-0144",
        title: "Invalid selectable option",
        cause: "`selectable` must be one of none/single/multi; the MVP table pattern supports `multi` only.",
        fix: "Set `selectable = \"multi\"`.",
        example: "selectable = \"multi\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0145",
        title: "Too many Bool columns",
        cause: "MVP tables render at most one Bool column as a checkbox.",
        fix: "Keep a single Bool column (for example `done`).",
        example: "columns = [\"done\", \"title\", \"priority\", \"due\"]",
    },
    RuleDoc {
        code: "TREL-SPEC-0146",
        title: "Invalid bulk action",
        cause: "A bulk action is not supported in the MVP (`complete`, `delete`) or has no matching intent declaration.",
        fix: "Declare the intent under [patterns.<Screen>.intents.<action>] or remove it from `bulk`.",
        example: "[patterns.Tasks.intents.delete]\ntitle = \"Delete tasks\"\nrisk = \"destructive\"\nconfirm = \"always\"\nundoable = true",
    },
    RuleDoc {
        code: "TREL-SPEC-0147",
        title: "Duplicate table column",
        cause: "A column appears more than once in `columns`.",
        fix: "List each column once.",
        example: "columns = [\"done\", \"title\"]",
    },
    RuleDoc {
        code: "TREL-SPEC-0200",
        title: "Invalid form field",
        cause: "A dialog field does not exist on the record, is `id`, is duplicated, or has a type not supported in forms (MVP forms accept Text, Date, Date?, Bool, Enum).",
        fix: "Use one of the fields listed in `expected`.",
        example: "fields = [\"title\", \"priority\", \"due\"]",
    },
    RuleDoc {
        code: "TREL-SPEC-0201",
        title: "Unknown dialog open_from intent",
        cause: "`open_from` references an intent that is not declared under [patterns.<Screen>.intents.<name>].",
        fix: "Declare the intent or fix the reference (`Tasks.create`, `Tasks.edit`).",
        example: "open_from = [\"Tasks.create\", \"Tasks.edit\"]",
    },
    RuleDoc {
        code: "TREL-SPEC-0203",
        title: "Dialog and table records differ",
        cause: "In the MVP a dialog edits the same record type as its table screen.",
        fix: "Set the dialog's `records` to the table's record type.",
        example: "[dialogs.TaskForm]\nrecords = \"Task\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0300",
        title: "Unknown intent",
        cause: "The intent key is not one of the pattern intents supported by the MVP.",
        fix: "Use one of: create, edit, complete, delete.",
        example: "[patterns.Tasks.intents.create]\ntitle = \"Create task\"\nrisk = \"write\"\nconfirm = \"never\"\nundoable = true",
    },
    RuleDoc {
        code: "TREL-SPEC-0301",
        title: "Invalid risk/confirm/undoable combination",
        cause: "Risk must be read|write|destructive|external. Destructive and external intents cannot use confirm = \"never\"; external intents cannot be undoable.",
        fix: "Set confirm to always/when_tainted for destructive/external intents and undoable = false for external ones.",
        example: "risk = \"destructive\"\nconfirm = \"always\"\nundoable = true",
    },
    RuleDoc {
        code: "TREL-SPEC-0302",
        title: "Invalid handler hook",
        cause: "The handler path is not a Rust path (`module::function`) or is attached to an intent that does not accept a handler.",
        fix: "Use `rules::clean_draft` style paths on `create` and `edit` intents only.",
        example: "handler = \"rules::clean_draft\"",
    },
    RuleDoc {
        code: "TREL-SPEC-0303",
        title: "MVP scope exceeded",
        cause: "MVP supports exactly one table screen and at most one form dialog.",
        fix: "Reduce the spec to one screen and zero or one dialog.",
        example: "[screens.Tasks]\n# one screen\n[dialogs.TaskForm]\n# one dialog",
    },
    RuleDoc {
        code: "TREL-SPEC-0305",
        title: "Invalid init hook",
        cause: "`app.init` is not a Rust path.",
        fix: "Use a path such as `rules::seed_tasks` pointing to `fn(&mut Ctx) -> Vec<Task>`.",
        example: "[app]\nname = \"Tasks\"\ninit = \"rules::seed_tasks\"",
    },
    RuleDoc {
        code: "TREL-GEN-0001",
        title: "Generated file was modified by hand",
        cause: "A file under src/generated differs from what the code generator produces for the current spec (its spec-hash still matches, so it was edited manually).",
        fix: "Move the change into app.toml or rules.rs, then run `trel gen`.",
        example: "trel gen",
    },
    RuleDoc {
        code: "TREL-GEN-0002",
        title: "Generated file is out of date",
        cause: "app.toml changed after the last generation (or the generated file was removed).",
        fix: "Run `trel gen` and review the diff.",
        example: "trel gen",
    },
    RuleDoc {
        code: "TREL-BUILD-0001",
        title: "cargo check failed",
        cause: "The spec and generated files are valid, but the Rust compiler rejected the project.",
        fix: "Read the compiler output above. If the error points into src/generated, change app.toml or rules.rs and run `trel gen` instead of editing generated code.",
        example: "trel gen && trel check",
    },
    RuleDoc {
        code: "TREL-GEN-0003",
        title: "Unexpected file in generated directory",
        cause: "src/generated contains a file that is not produced by the generator.",
        fix: "Move hand-written code out of src/generated (for example into rules.rs) and delete the extra file.",
        example: "src/rules.rs",
    },
];
