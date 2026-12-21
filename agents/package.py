"""Package one portable skill for project discovery and for direct ZIP import."""
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

here = Path(__file__).resolve().parent
skill = here / 'read-motion-photo'
out = here.parent / 'artifacts'
out.mkdir(exist_ok=True)
for name, roots in (
    ('VoXnip-Project-Skills', ['.agents/skills', '.claude/skills']),
    ('read-motion-photo', ['']),
):
    with ZipFile(out / f'{name}.zip', 'w', ZIP_DEFLATED) as archive:
        for dest in roots:
            for path in ['SKILL.md', 'scripts/extract.py', 'agents/openai.yaml']:
                archive.write(skill / path, Path(dest) / skill.name / path)
