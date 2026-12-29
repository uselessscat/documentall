#!/usr/bin/env bash
# Add to an exported viewer what an agent needs to learn `dall` without
# running JavaScript: llms.txt, the skill, and the text of index.html that
# points to them. This is for the site of documentall, not for every export.
set -euo pipefail

site=${1:?Usage: scripts/site.sh <export folder>}
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
skill="$here/../.agents/skills/documentall"
index="$site/index.html"

fail() { echo "site.sh: $1" >&2; exit 1; }

rm -rf "$site/skill"
cp -R "$skill" "$site/skill"
cp "$here/site/llms.txt" "$site/llms.txt"

grep -qF '<div id="app"></div>' "$index" || fail "$index has no empty #app to fill"
sed -e '/<div id="app"><\/div>/{' -e "r $here/site/help.html" -e 'd' -e '}' \
    -e 's|^\( *\)</head>|\1  <link rel="describedby" type="text/plain" href="./llms.txt" />\n&|' \
    "$index" > "$index.new"
mv "$index.new" "$index"
for text in 'rel="describedby"' 'href="./llms.txt">llms.txt' 'href="./skill/SKILL.md"'; do
    grep -qF "$text" "$index" || fail "$index does not have: $text"
done

# Every relative link of the text for agents leads to a file of the site.
while IFS= read -r file; do
    while IFS= read -r link; do
        path=${link%%#*}
        case $path in "" | *://*) continue ;; esac
        test -f "$(dirname "$file")/$path" || fail "broken link in $file: $link"
    done < <(grep -oE '\]\([^) ]+\)' "$file" | sed -e 's/^](//' -e 's/)$//')
done < <(printf '%s\n' "$site/llms.txt"; find "$site/skill" -name '*.md')

echo "Text for agents added to $site"
