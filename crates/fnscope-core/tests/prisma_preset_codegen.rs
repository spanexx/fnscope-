//! Preset database strings must reach the framework-neutral Prisma emitter.

use std::path::{Path, PathBuf};

use fnscope_core::codegen::schema_file_path;
use fnscope_core::{plan_generation, GenerateInput};
use fnscope_model::{ProjectBlueprint, SchemaField, SchemaRecord};

fn temp_root() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "fnscope-prisma-preset-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("temp root");
    path
}

fn schema() -> SchemaRecord {
    SchemaRecord {
        id: "sch_user".to_owned(),
        name: "User".to_owned(),
        description: None,
        fields: vec![SchemaField {
            id: "fld_id".to_owned(),
            name: "id".to_owned(),
            field_type: "uuid".to_owned(),
            required: true,
            constraints: Default::default(),
        }],
        relations: Vec::new(),
        origin: "authored".to_owned(),
        source_file: None,
    }
}

#[test]
fn prisma_preset_database_string_matches_case_insensitively() {
    let root = temp_root();
    let schemas = [schema()];
    let drafts = [];
    for database in ["PostgreSQL + Prisma", "postgresql + prisma", "Prisma"] {
        let blueprint = ProjectBlueprint {
            name: "demo".to_owned(),
            language: "TypeScript".to_owned(),
            framework: Some("NestJS".to_owned()),
            database: Some(database.to_owned()),
            notes: None,
        };
        let input = GenerateInput {
            root: Path::new(&root),
            blueprint: Some(&blueprint),
            schemas: &schemas,
            drafts: &drafts,
            overwrite: false,
        };
        assert_eq!(
            schema_file_path(&input),
            "prisma/schema.prisma",
            "preset {database}"
        );
        let plan = plan_generation(&input).expect("plan");
        assert!(
            plan.files
                .iter()
                .any(|file| file.path == "prisma/schema.prisma"),
            "preset {database} must emit the Prisma schema path"
        );
    }
    let _ = std::fs::remove_dir_all(root);
}
