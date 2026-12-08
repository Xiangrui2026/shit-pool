#!/bin/sh
set -eu
umask 077

case "$1" in
    questions|answers) ;;
    *) exit 2 ;;
esac

cat > /tmp/input.zip
unzip -q /tmp/input.zip
rm /tmp/input.zip
ln -s /usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc ./NotoSerifCJK-Regular.ttc
report_failure() {
    # Emit only the TeX error category and source line. Question text stays out of logs.
    sed -n '/^! /{s/^! /tex-error:/;p;q;}' /tmp/compile.log >&2 || true
    sed -n '/^l\.[0-9][0-9]* /{s/^l\.\([0-9][0-9]*\) .*/tex-line:\1/;p;q;}' /tmp/compile.log >&2 || true
    if grep -q 'Undefined control sequence' /tmp/compile.log 2>/dev/null; then
        echo 'diagnostic:undefined_control_sequence' >&2
    elif grep -q 'File .* not found' /tmp/compile.log 2>/dev/null; then
        echo 'diagnostic:missing_tex_file' >&2
    else
        echo 'diagnostic:tex_compile_error' >&2
    fi
}
for pass in 1 2; do
    xelatex -no-shell-escape -interaction=nonstopmode -halt-on-error \
        -jobname="$1" "$1.tex" >> /tmp/compile.log 2>&1 || {
            report_failure
            exit 1
        }
done
if grep -q 'Missing character:' "$1.log"; then
    sed -n 's/^Missing character:.*(U+\([0-9A-Fa-f][0-9A-Fa-f]*\)).*/missing-glyph:U+\1/p' "$1.log" | sort -u | head -20 >&2
    echo 'diagnostic:missing_character' >&2
    exit 1
fi
if grep -Eq 'Overfull .box' "$1.log"; then
    echo 'diagnostic:overfull_box' >&2
    exit 1
fi
cat "$1.pdf"
