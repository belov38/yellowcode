use std::io::Write;
use std::path::PathBuf;

use mdconf::cf_patch::{PatchOp, PatchOptions, apply_patch, plan_patch};
use serde_json::json;

use super::metadata::Format;
use super::module::write_json;

fn format_op_text(op: &PatchOp) -> String {
    match op {
        PatchOp::UpdateModule {
            object_path,
            module_kind,
            entry_name,
            source_file,
            created,
        } => {
            let action = if *created {
                "создание"
            } else {
                "изменение"
            };
            format!(
                "  Модуль ({action}): {object_path}.{module_kind} [{entry_name}] <- {source_file}"
            )
        }
        PatchOp::UpdateForm {
            object_path,
            entry_name,
            source_file,
            module_file,
            ..
        } => match module_file {
            Some(mf) => format!("  Форма: {object_path} [{entry_name}] <- {source_file}, {mf}"),
            None => {
                format!("  Форма: {object_path} [{entry_name}] <- {source_file} (модуль сохранён)")
            }
        },
        PatchOp::UpdateTemplate {
            object_path,
            template_type,
            entry_name,
            source_files,
            created,
        } => {
            let action = if *created {
                "создание"
            } else {
                "изменение"
            };
            format!(
                "  Макет ({action}, {template_type}): {object_path} [{entry_name}] <- {}",
                source_files.join(", ")
            )
        }
        PatchOp::UpdateRoleRights {
            role_name,
            entry_name,
            source_file,
            created,
            ..
        } => {
            let action = if *created {
                "создание"
            } else {
                "изменение"
            };
            format!("  Права роли ({action}): Role.{role_name} [{entry_name}] <- {source_file}")
        }
        PatchOp::AddRole {
            role_name,
            role_id,
            source_file,
            rights_file,
            ..
        } => match rights_file {
            Some(rf) => {
                format!("  Новая роль: Role.{role_name} [{role_id}] <- {source_file}, {rf}")
            }
            None => format!("  Новая роль: Role.{role_name} [{role_id}] <- {source_file}"),
        },
        PatchOp::UpdateMetadataObject {
            object_path,
            entry_name,
            source_file,
            added_children,
            updated_children,
            ..
        } => {
            let mut details = Vec::new();
            if !added_children.is_empty() {
                details.push(format!("добавлено: {}", added_children.join(", ")));
            }
            if !updated_children.is_empty() {
                details.push(format!("обновлено: {}", updated_children.join(", ")));
            }
            if details.is_empty() {
                format!("  Метаданные (изменение): {object_path} [{entry_name}] <- {source_file}")
            } else {
                format!(
                    "  Метаданные (изменение): {object_path} [{entry_name}] ({}) <- {source_file}",
                    details.join("; ")
                )
            }
        }
        PatchOp::AddMetadataObject {
            object_path,
            entry_name,
            source_file,
            created_children,
            ..
        } => {
            if created_children.is_empty() {
                format!("  Новый объект: {object_path} [{entry_name}] <- {source_file}")
            } else {
                format!(
                    "  Новый объект: {object_path} [{entry_name}] ({}) <- {source_file}",
                    created_children.join(", ")
                )
            }
        }
    }
}

pub fn run(
    base_cf: PathBuf,
    from_dir: PathBuf,
    output: Option<PathBuf>,
    dry_run: bool,
    format: Format,
    out: &mut dyn Write,
) -> crate::Result<()> {
    if dry_run {
        let plan = plan_patch(&base_cf, &from_dir)?;
        let base_shown = super::convert::display_path(&base_cf);
        let from_shown = super::convert::display_path(&from_dir);
        match format {
            Format::Json => {
                let value = json!({
                    "dryRun": true,
                    "base": base_shown,
                    "from": from_shown,
                    "operations": plan.ops,
                });
                write_json(out, &value)?;
            }
            Format::Text => {
                writeln!(
                    out,
                    "Пробный прогон (без записи): {} операций",
                    plan.ops.len()
                )?;
                for op in &plan.ops {
                    writeln!(out, "{}", format_op_text(op))?;
                }
            }
        }
        return Ok(());
    }

    let output_cf = output.ok_or_else(|| {
        crate::Error::from("не указан --output <OUT.cf> (обязателен без --dry-run)")
    })?;
    let output_shown = super::convert::display_path(&output_cf);
    if std::fs::symlink_metadata(&output_cf).is_ok() {
        return Err(crate::Error::from(format!(
            "файл вывода уже существует и не будет перезаписан: {output_shown}"
        )));
    }

    let report = apply_patch(&base_cf, &from_dir, &output_cf, &PatchOptions::default())?;
    let base_shown = super::convert::display_path(&base_cf);
    let from_shown = super::convert::display_path(&from_dir);
    match format {
        Format::Json => {
            let value = json!({
                "dryRun": false,
                "base": base_shown,
                "from": from_shown,
                "output": output_shown,
                "modifiedEntries": report.modified_entries,
                "addedEntries": report.added_entries,
                "untouchedEntries": report.untouched_entries,
                "versionsUpdated": report.versions_updated,
                "verified": report.verified,
                "operations": report.operations,
            });
            write_json(out, &value)?;
        }
        Format::Text => {
            writeln!(out, "Записан файл: {output_shown}")?;
            for op in &report.operations {
                writeln!(out, "{}", format_op_text(op))?;
            }
            writeln!(
                out,
                "Итого: изменено записей {}, добавлено {}, без изменений {}, обновлено версий {}, проверка: {}",
                report.modified_entries,
                report.added_entries,
                report.untouched_entries,
                report.versions_updated,
                if report.verified {
                    "OK"
                } else {
                    "пропущена"
                }
            )?;
        }
    }
    Ok(())
}
