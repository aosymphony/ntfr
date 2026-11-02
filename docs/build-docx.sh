#!/usr/bin/env bash
# Thin delegator — this repo's office twins (docs/md + README → docs/docx,
# docs/pdf; why-we-win → docs/pptx) are built by THE shared office builder of
# the docs family, office/build-docx.sh; outputs land here as before.
#   docs/build-docx.sh [STEM]          (or: aoex docs office <repo> [--doc STEM])
# AO_DOCS_ROOT overrides where ao-docs is (default: the sibling checkout).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="${AO_DOCS_ROOT:-$here/../../ao-docs}"
exec bash "$root/office/build-docx.sh" --docs-dir "$here" "$@"
