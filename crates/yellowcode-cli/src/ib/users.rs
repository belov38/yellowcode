use std::{io::Write, path::PathBuf};
use yellowcode_core::users;

#[derive(Clone, Copy, clap::ValueEnum)]
enum Format {
    Text,
    Json,
}

pub(crate) fn write_notice(err: &mut dyn Write) {
    let _ = writeln!(
        err,
        "Изменения записываются напрямую в файл базы. Сначала закройте базу в 1С и сделайте резервную копию: при сбое записи или питания база может быть повреждена. Автоматической резервной копии и восстановления нет.\nChanges are written directly to the infobase file. Close the infobase in 1C and make a backup first: a write or power failure can damage the infobase. There is no automatic backup or recovery."
    );
    let _ = err.flush();
}

pub(crate) const EXAMPLES: &str = "\
Linux и macOS: установка пустого пароля. Windows: создание, изменение, установка пустого пароля и удаление пользователей. При YELLOWCODE_READONLY=1 команда отказывает с кодом 4.

Примеры:
  # Список пользователей
  yellowcode ib users list base

  # Список в JSON-файл
  yellowcode ib users list base --format json > users.json

  # Карточка пользователя по имени (регистр не важен)
  yellowcode ib users show base Администратор

  # Карточка по UUID, если имена повторяются в разных областях данных
  yellowcode ib users show base 11111111-1111-1111-1111-111111111111

  # Создать пользователя с пустым паролем и явно указанной ролью
  yellowcode ib users create base --name Оператор --roles 11111111-1111-1111-1111-111111111111

  # Изменить полное имя, сохранив пароль
  yellowcode ib users edit base Оператор --full-name \"Сергей Иванов\"

  # Удалить выбранного пользователя с подтверждением
  yellowcode ib users delete base Оператор --confirm

  # Очистить пароль выбранного пользователя с подтверждением
  yellowcode ib users clear-password base Администратор --confirm

  # Очистить пароли всех подходящих пользователей с подтверждением
  yellowcode ib users clear-password base --all --confirm";

macro_rules! mutation_help {
    ($examples:literal) => {
        concat!(
            "\
Изменения записываются напрямую в файл базы. Сначала закройте базу в 1С и сделайте резервную копию: при сбое записи или питания база может быть повреждена. Автоматической резервной копии и восстановления нет.

Linux и macOS: установка пустого пароля. Windows: создание, изменение, установка пустого пароля и удаление пользователей. При YELLOWCODE_READONLY=1 команда отказывает с кодом 4.

Примеры:
",
            $examples
        )
    };
}

const LIST_EXAMPLES: &str = "\
Примеры:
  # Список пользователей
  yellowcode ib users list base

  # Список в JSON-файл
  yellowcode ib users list base --format json > users.json

  # Быстрее на большой конфигурации: роли без имён, только UUID
  yellowcode ib users list base/1Cv8.1CD --no-role-names";

const SHOW_EXAMPLES: &str = "\
Примеры:
  # Карточка пользователя по имени (регистр не важен)
  yellowcode ib users show base Администратор

  # Карточка по UUID, если имена повторяются в разных областях данных
  yellowcode ib users show base 11111111-1111-1111-1111-111111111111

  # В JSON
  yellowcode ib users show base Администратор --format json";

const CREATE_HELP: &str = mutation_help!("  # Пользователь с пустым паролем и одной ролью (UUID роли — из ib users show)
  yellowcode ib users create base --name Оператор --roles 11111111-1111-1111-1111-111111111111

  # С полным именем, скрытый из списка выбора при входе
  yellowcode ib users create base --name Обмен --full-name \"Служебный обмен\" --roles 11111111-1111-1111-1111-111111111111 --show-in-list false");

const EDIT_HELP: &str = mutation_help!("  # Изменить полное имя, сохранив пароль
  yellowcode ib users edit base Оператор --full-name \"Сергей Иванов\"

  # Заменить роли
  yellowcode ib users edit base Оператор --roles 11111111-1111-1111-1111-111111111111,22222222-2222-2222-2222-222222222222

  # Скрыть из списка выбора при входе
  yellowcode ib users edit base Оператор --show-in-list false");

const DELETE_HELP: &str = mutation_help!(
    "  # Удалить пользователя с подтверждением
  yellowcode ib users delete base Оператор --confirm

  # Удалить по UUID, если имена повторяются
  yellowcode ib users delete base 11111111-1111-1111-1111-111111111111 --confirm"
);

const CLEAR_PASSWORD_HELP: &str = mutation_help!(
    "  # Пустой пароль пользователю
  yellowcode ib users clear-password base Администратор --confirm

  # Пустой пароль всем подходящим пользователям базы
  yellowcode ib users clear-password base --all --confirm

  # То же в файловой базе, загруженной из DT
  yellowcode convert backup.dt --to 1cd --output new-base/1Cv8.1CD
  yellowcode ib users clear-password new-base/1Cv8.1CD Администратор --confirm"
);

#[derive(clap::Args)]
pub(crate) struct Base {
    #[arg(help = "Каталог информационной базы или её файл 1Cv8.1CD")]
    base: PathBuf,
    #[arg(
        long,
        value_enum,
        help = "Формат вывода; по умолчанию текст в терминале и JSON при перенаправлении"
    )]
    format: Option<Format>,
}

#[derive(clap::Args)]
pub(crate) struct RoleNames {
    #[arg(
        long,
        help = "Не читать конфигурацию ради имён ролей: роли выводятся только UUID (быстрее на больших конфигурациях)"
    )]
    no_role_names: bool,
}

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    #[command(
        about = "Список пользователей базы (без паролей и других секретов)",
        after_help = LIST_EXAMPLES
    )]
    List {
        #[command(flatten)]
        base: Base,
        #[command(flatten)]
        names: RoleNames,
    },
    #[command(
        about = "Карточка пользователя по имени или UUID; UUID нужен, если имена повторяются в разных областях данных",
        after_help = SHOW_EXAMPLES
    )]
    Show {
        #[command(flatten)]
        base: Base,
        #[arg(help = "Имя или UUID пользователя")]
        name: String,
        #[command(flatten)]
        names: RoleNames,
    },
    /// Create a user with an empty password and an explicit role set.
    #[command(
        about = "Создать пользователя с пустым паролем и явно заданным набором ролей",
        after_help = CREATE_HELP
    )]
    Create {
        #[command(flatten)]
        base: Base,
        /// New user name.
        #[arg(long, help = "Имя нового пользователя")]
        name: String,
        /// Full name; defaults to empty.
        #[arg(long, default_value = "", help = "Полное имя; по умолчанию пустое")]
        full_name: String,
        /// Role UUIDs from the current configuration, separated by commas; may be repeated.
        #[arg(
            long,
            value_delimiter = ',',
            required_unless_present = "clear_roles",
            conflicts_with = "clear_roles",
            help = "UUID ролей текущей конфигурации через запятую; параметр можно повторять (обязательно указать --roles или --clear-roles)"
        )]
        roles: Option<Vec<String>>,
        /// Explicitly assign an empty role set.
        #[arg(long, help = "Явно назначить пустой набор ролей")]
        clear_roles: bool,
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set, help = "Показывать пользователя в списке выбора при входе (true или false)")]
        show_in_list: bool,
    },
    /// Edit only supplied public fields, preserving the existing password.
    #[command(
        about = "Изменить только указанные поля пользователя, сохранив существующий пароль",
        after_help = EDIT_HELP
    )]
    Edit {
        #[command(flatten)]
        base: Base,
        /// User name or UUID; use UUID when names are ambiguous.
        #[arg(help = "Имя или UUID пользователя; при совпадении имён укажите UUID")]
        identity: String,
        /// Replace the user name.
        #[arg(long, help = "Новое имя пользователя")]
        name: Option<String>,
        /// Replace the full name; an empty value clears it.
        #[arg(long, help = "Новое полное имя; пустое значение очищает его")]
        full_name: Option<String>,
        /// Replace roles with these configuration UUIDs, separated by commas; may be repeated.
        #[arg(
            long,
            value_delimiter = ',',
            conflicts_with = "clear_roles",
            help = "Заменить роли указанными UUID конфигурации через запятую; параметр можно повторять"
        )]
        roles: Option<Vec<String>>,
        /// Replace roles with an empty set; omission preserves roles.
        #[arg(
            long,
            help = "Заменить роли пустым набором; без параметра роли сохраняются"
        )]
        clear_roles: bool,
        /// Set true or false; omission preserves the current value.
        #[arg(long, action = clap::ArgAction::Set, help = "Задать true или false; без параметра текущее значение сохраняется")]
        show_in_list: Option<bool>,
    },
    /// Delete the selected user with explicit confirmation.
    #[command(
        about = "Удалить выбранного пользователя с явным подтверждением",
        after_help = DELETE_HELP
    )]
    Delete {
        #[command(flatten)]
        base: Base,
        /// User name or UUID; use UUID when names are ambiguous.
        #[arg(help = "Имя или UUID пользователя; при совпадении имён укажите UUID")]
        identity: String,
        /// Confirm deletion of the selected user in the current snapshot.
        #[arg(
            long,
            required = true,
            help = "Подтвердить удаление выбранного пользователя в текущем состоянии базы"
        )]
        confirm: bool,
        /// Additional sole-user intent: a userless base opens with full rights. Requires native qualification.
        #[arg(
            long,
            help = "Дополнительно подтвердить удаление последнего пользователя: база откроется с полными правами. Эта операция пока не поддерживается"
        )]
        allow_last_user: bool,
    },
    /// Clear the selected user's password or all eligible users' passwords with explicit confirmation.
    #[command(
        about = "Очистить пароль выбранного пользователя или всех подходящих пользователей с явным подтверждением",
        after_help = CLEAR_PASSWORD_HELP
    )]
    ClearPassword {
        #[command(flatten)]
        base: Base,
        /// User name or UUID; use UUID when names are ambiguous.
        #[arg(
            required_unless_present = "all",
            conflicts_with = "all",
            help = "Имя или UUID пользователя; при совпадении имён укажите UUID (не используется с --all)"
        )]
        identity: Option<String>,
        /// Clear passwords for all eligible users in one transaction.
        #[arg(
            long,
            conflicts_with = "identity",
            help = "Очистить пароли всех подходящих пользователей базы (неподходящие пропускаются со сводкой)"
        )]
        all: bool,
        /// Confirm the explicit password operation.
        #[arg(long, required = true, help = "Подтвердить установку пустого пароля")]
        confirm: bool,
    },
}

impl Command {
    pub(crate) fn is_mutation(&self) -> bool {
        self.effect() == crate::readonly::Effect::Change
    }
}

pub(crate) fn committed_output_error() -> yellowcode_core::Error {
    std::io::Error::other("changes committed but output failed; do not retry automatically").into()
}

pub(crate) fn run(command: Command, out: &mut dyn Write, tty: bool) -> yellowcode_core::Result<()> {
    match command {
        Command::List { base, names } => read(base, None, names, out, tty),
        Command::Show { base, name, names } => read(base, Some(name), names, out, tty),
        Command::Create {
            base,
            name,
            full_name,
            roles,
            clear_roles: _,
            show_in_list,
        } => write(
            base,
            users::UserAction::Create {
                draft: users::UserDraft {
                    name,
                    full_name,
                    roles: roles.unwrap_or_default(),
                    show_in_list,
                },
            },
            false,
            false,
            out,
            tty,
        ),
        Command::Edit {
            base,
            identity,
            name,
            full_name,
            roles,
            clear_roles,
            show_in_list,
        } => write(
            base,
            users::UserAction::Update {
                identity,
                patch: users::UserPatch {
                    name,
                    full_name,
                    roles: if clear_roles { Some(Vec::new()) } else { roles },
                    show_in_list,
                },
            },
            false,
            false,
            out,
            tty,
        ),
        Command::Delete {
            base,
            identity,
            confirm,
            allow_last_user,
        } => write(
            base,
            users::UserAction::Delete { identity },
            confirm,
            allow_last_user,
            out,
            tty,
        ),
        Command::ClearPassword {
            base,
            identity,
            all,
            confirm,
        } => {
            if all {
                clear_all(base, confirm, out, tty)
            } else {
                let identity = identity.ok_or(users::UserWriteError::InvalidInput("identity"))?;
                write(
                    base,
                    users::UserAction::ClearPassword { identity },
                    confirm,
                    false,
                    out,
                    tty,
                )
            }
        }
    }
}

impl Base {
    fn json(&self, tty: bool) -> bool {
        matches!(
            self.format
                .unwrap_or(if tty { Format::Text } else { Format::Json }),
            Format::Json
        )
    }
}

fn write(
    base: Base,
    action: users::UserAction,
    confirmed: bool,
    allow_last_user: bool,
    out: &mut dyn Write,
    tty: bool,
) -> yellowcode_core::Result<()> {
    let snapshot = users::write_snapshot(&base.base)?;
    let outcome = users::apply(
        &base.base,
        &users::UserWriteRequest {
            revision: snapshot.revision,
            confirmed,
            allow_last_user,
            action,
        },
    )?;
    publish_outcome(&outcome, base.json(tty), out)
}

fn clear_all(
    base: Base,
    confirmed: bool,
    out: &mut dyn Write,
    tty: bool,
) -> yellowcode_core::Result<()> {
    let snapshot = users::write_snapshot(&base.base)?;
    let outcome = users::clear_all_passwords(
        &base.base,
        &users::ClearAllPasswordsRequest {
            revision: snapshot.revision,
            confirmed,
        },
    )?;
    publish_clear_all_outcome(&outcome, base.json(tty), out)
}

fn publish_clear_all_outcome(
    outcome: &users::ClearAllPasswordsOutcome,
    json: bool,
    out: &mut dyn Write,
) -> yellowcode_core::Result<()> {
    let result = (|| -> yellowcode_core::Result<()> {
        if json {
            users::write_json(out, outcome)?;
        } else {
            users::write_clear_all_outcome(out, outcome)?;
        }
        Ok(())
    })();
    result.map_err(|_| committed_output_error())
}

fn publish_outcome(
    outcome: &users::UserWriteOutcome,
    json: bool,
    out: &mut dyn Write,
) -> yellowcode_core::Result<()> {
    let result = (|| -> yellowcode_core::Result<()> {
        if json {
            users::write_json(out, outcome)?;
        } else {
            if let Some(card) = &outcome.user {
                users::write_card(out, card)?;
            }
            if let Some(id) = &outcome.deleted_id {
                writeln!(out, "Deleted UUID: {id}")?;
            }
            writeln!(out, "Users remaining: {}", outcome.users_remaining)?;
            writeln!(out, "Revision: {}", outcome.revision)?;
        }
        Ok(())
    })();
    result.map_err(|_| committed_output_error())
}

fn refuse_dt(base: &std::path::Path) -> yellowcode_core::Result<()> {
    use yellowcode_core::viewer::source;
    if matches!(
        source::detect(&source::resolve(base)),
        Ok(source::SourceKind::Dt)
    ) {
        return Err(format!(
            "{}: users read a file infobase (1Cv8.1CD); a DT is not supported, restore it with `yellowcode convert --to 1cd` first",
            base.display()
        )
        .into());
    }
    Ok(())
}

fn read(
    base: Base,
    name: Option<String>,
    names: RoleNames,
    out: &mut dyn Write,
    tty: bool,
) -> yellowcode_core::Result<()> {
    refuse_dt(&base.base)?;
    let named = !names.no_role_names;
    let Some(name) = name else {
        return users::write_all(&base.base, base.json(tty), named, out);
    };
    let card = users::find_in(&base.base, &name, named)?;
    if base.json(tty) {
        users::write_json(out, &card)?;
    } else {
        users::write_card(out, &card)?;
    }
    Ok(())
}
