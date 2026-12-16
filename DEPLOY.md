# Landing page deployment (Cloudflare Pages)

## Live

- **URL:** https://openbrowse.pages.dev
- **Project:** `openbrowse` (Cloudflare Pages, direct upload — no Git integration)
- **Production branch:** `main`
- **Account:** Nruggieri@gmail.com (`a5c6a461869696a2c70eaef207ef03b2`)
- **Source:** `landing/index.html` (single file, no build step)

## Why not `openscreen.pages.dev`

`openscreen.pages.dev` was already taken by someone else; `openbrowse.pages.dev` was free.

## Deploy

```sh
cd landing
npx wrangler pages deploy . --project-name openbrowse --branch main --commit-dirty=true
```

Notes:
- Wrangler ≥ 4.173 tries to delegate `pages project create` to the new Workers flow
  (would yield a `workers.dev` URL and scaffold junk files). The project was created
  once via the Pages REST API (`POST /accounts/{id}/pages/projects`) using the wrangler
  OAuth token (`~/.wrangler/config/default.toml`, scope `pages:write`).
- Deployments via `wrangler pages deploy` alias to the production URL automatically.
- Every deployment also gets a preview URL `https://<hash>.openbrowse.pages.dev`.

## Content decisions

- One-line install shown: `opencode plugin add opencode-openbrowse`
  ⚠️ **Pending:** npm package `opencode-openbrowse` is not published yet
  (see STATUS.md distribution checklist). Until it is, the one-liner fails for
  visitors — either publish first or swap the command for the git-clone quickstart.
- Dark minimal design; install box + feature cards have sky-blue (`#7dd3fc`) border
  glows (added 2026-12-14 after feedback that the first version had no visible glow).

## TODO / open items

- [ ] Publish `opencode-openbrowse` to npm (or change the install line).
- [ ] GitHub remote `vortex-303/openbrowse` not created yet (STATUS.md).