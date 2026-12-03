#!/bin/sh
# Lefthook 2.2.4 output from a type check followed by a failed lint check.
printf '%b\n' '\033[38;2;56;56;56m╭─────────────────────────────────────────╮\033[m'
printf '%b\n' '\033[38;2;56;56;56m│\033[m 🥊 lefthook  v2.2.4   hook:  \033[1mpre-commit\033[m \033[38;2;56;56;56m│\033[m
\033[38;2;56;56;56m╰─────────────────────────────────────────╯\033[m
┃  npm run typecheck ❯ 

> typecheck
> node typecheck.cjs

♦ Types generated in .nuxt.

┃  npm run lint ❯ 

> lint
> node lint.cjs

app/app.tsx
  3:10  error  Newline required at end of file but not found  @stylistic/eol-last
  3:10  error  Missing semicolon                         @stylistic/semi

✖ 2 problems (2 errors, 0 warnings)

exit status 1
\033[38;2;56;56;56m  ────────────────────────────────────\033[m
summary: (done in 0.24 seconds)
✔️ npm run typecheck (0.12 seconds)
🥊 npm run lint (0.12 seconds)' >&2
exit 3
