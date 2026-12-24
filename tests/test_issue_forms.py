"""The GitHub issue forms: a mistake in one only shows on GitHub, once merged.

The rules are GitHub's own, from « Syntax for GitHub's form schema » and
« Common validation errors when creating issue forms ».
"""

import re
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
FORMS = sorted((ROOT / ".github" / "ISSUE_TEMPLATE").iterdir())
CHOOSER = "https://github.com/albrones/whispy/issues/new/choose"

# type -> (required attributes, optional attributes)
ELEMENTS = {
    "markdown": ({"value"}, set()),
    "input": ({"label"}, {"description", "placeholder", "value"}),
    "textarea": ({"label"}, {"description", "placeholder", "value", "render"}),
    "dropdown": ({"label", "options"}, {"description", "multiple", "default"}),
}


def test_there_are_three_forms():
    assert [form.name for form in FORMS] == ["1-bug.yml", "2-works.yml", "3-idea.yml"]


@pytest.mark.parametrize("path", FORMS, ids=lambda p: p.name)
def test_the_form_follows_github_syntax(path: Path):
    form = yaml.safe_load(path.read_text(encoding="utf-8"))
    assert set(form) == {"name", "description", "title", "labels", "body"}
    assert all(isinstance(form[key], str) for key in ("name", "description", "title"))
    ids, labels = [], []
    for element in form["body"]:
        required, optional = ELEMENTS[element["type"]]
        attributes = element["attributes"]
        assert required <= set(attributes) <= required | optional
        if element["type"] == "markdown":
            assert set(element) == {"type", "attributes"}
            continue
        assert set(element) <= {"type", "id", "attributes", "validations"}
        assert set(element.get("validations", {})) <= {"required"}
        assert re.fullmatch(r"[\w-]+", element["id"], re.ASCII)
        assert "password" not in attributes["label"].lower()
        ids.append(element["id"])
        labels.append(attributes["label"])
        options = attributes.get("options", [])
        assert all(isinstance(option, str) and option.lower() != "none" for option in options)
        assert len(set(options)) == len(options)
    assert ids and len(set(ids)) == len(ids)
    assert len(set(labels)) == len(labels)


@pytest.mark.parametrize(
    "page", ["website/index.html", "website/fr/index.html", "website/docs/troubleshooting.html", "README.md"]
)
def test_the_forms_are_linked(page: str):
    assert CHOOSER in (ROOT / page).read_text(encoding="utf-8")
