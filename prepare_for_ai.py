
#!/usr/bin/env python3
import os
import json
import shutil
import zipfile
import platform
from pathlib import Path
from datetime import datetime, timezone

ROOT = Path.cwd()
OUT = ROOT / "_ai_project_export"
ARCHIVE = ROOT / "rust_project_for_ai.zip"

EXCLUDE_DIRS = {
    ".git", "target", "node_modules", ".idea",
    ".vscode", "dist", "build", ".next",
    "__pycache__", ".venv", "venv",
    "_ai_project_export"
}

EXCLUDE_NAMES = {
    ".env", ".env.local", ".env.production",
    "id_rsa", "id_ed25519", "credentials.json",
    "secrets.json", "secrets.toml",
    "config.local.toml", "config.local.json",
    "Cargo.lock"
}

SOURCE_EXTS = {
    ".rs", ".toml", ".md", ".yml", ".yaml",
    ".json", ".proto", ".html", ".css",
    ".js", ".ts", ".tsx", ".jsx", ".sql",
    ".sh", ".ps1", ".bat", ".py", ".xml",
    ".cs", ".go", ".c", ".h", ".cpp"
}

MAX_FILE_SIZE = 512 * 1024
MAX_TOTAL_SIZE = 20 * 1024 * 1024

def is_sensitive(path):
    name = path.name.lower()
    if name in EXCLUDE_NAMES:
        return True
    if path.suffix.lower() in {
        ".pem", ".key", ".p12", ".pfx", ".crt",
        ".db", ".sqlite", ".sqlite3"
    }:
        return True
    if any(x in name for x in (
        "secret", "credential", "password",
        "private_key", "token"
    )):
        return True
    return False

def main():
    if OUT.exists():
        shutil.rmtree(OUT)
    OUT.mkdir()

    manifest = []
    skipped = []
    tree = []
    total_size = 0

    for current, dirs, files in os.walk(ROOT):
        dirs[:] = sorted(
            d for d in dirs
            if d not in EXCLUDE_DIRS
            and not d.startswith(".")
        )

        for filename in sorted(files):
            path = Path(current) / filename
            if path == ARCHIVE or OUT in path.parents:
                continue

            rel = path.relative_to(ROOT)
            tree.append(str(rel))

            if is_sensitive(path):
                skipped.append([str(rel), "sensitive"])
                continue

            if path.suffix.lower() not in SOURCE_EXTS:
                skipped.append([str(rel), "file type"])
                continue

            size = path.stat().st_size
            if size > MAX_FILE_SIZE:
                skipped.append([str(rel), "too large"])
                continue

            if total_size + size > MAX_TOTAL_SIZE:
                skipped.append([str(rel), "size limit"])
                continue

            try:
                content = path.read_text(encoding="utf-8")
            except (UnicodeError, OSError):
                skipped.append([str(rel), "not readable"])
                continue

            dest = OUT / "source" / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(content, encoding="utf-8")

            total_size += size
            manifest.append({
                "path": str(rel),
                "bytes": size,
                "lines": len(content.splitlines())
            })

    (OUT / "PROJECT_TREE.txt").write_text(
        "\n".join(tree), encoding="utf-8"
    )

    (OUT / "MANIFEST.json").write_text(
        json.dumps({
            "created": datetime.now(timezone.utc).isoformat(),
            "platform": platform.platform(),
            "python": platform.python_version(),
            "files": manifest,
            "skipped": skipped
        }, ensure_ascii=False, indent=2),
        encoding="utf-8"
    )

    questions = """# Описание проекта

## 1. Назначение
ПО для показа презентаций на удалённом компьютере.

## 2. Целевые ОС
Указать: Windows / Linux / macOS.

## 3. Архитектура
Как связаны управляющий и удалённый компьютеры?

## 4. Передача данных
TCP / WebSocket / HTTP / WebRTC / другое?

## 5. Форматы презентаций
PPTX / PDF / изображения / видео / другое?

## 6. Управление
Браузер / отдельное приложение / мобильный клиент?

## 7. Основные проблемы Rust-версии
Что требуется улучшить?

## 8. Требования к новой реализации
Производительность, размер, установка, безопасность.
"""
    (OUT / "PROJECT_QUESTIONS.md").write_text(
        questions, encoding="utf-8"
    )

    with zipfile.ZipFile(
        ARCHIVE, "w", zipfile.ZIP_DEFLATED
    ) as archive:
        for path in OUT.rglob("*"):
            if path.is_file():
                archive.write(
                    path, path.relative_to(OUT)
                )

    print(f"Archive: {ARCHIVE}")
    print(f"Included files: {len(manifest)}")
    print(f"Skipped files: {len(skipped)}")
    print(f"Source size: {total_size / 1024:.1f} KB")
    print("Review the archive for secrets before sharing.")

if __name__ == "__main__":
    main()
