# Pages for the documentation site

Ready Starlight pages for the `paperust-site` repository — the site versions of the documents in
[`../ui/`](../ui/README.md). They live here until they are moved to the site.

To move them:

```sh
cp -R docs/site/interface ../paperust-site/src/content/docs/
```

and add a group to `sidebar` in the site's `astro.config.mjs`, after `Guides`:

```js
{
  label: "Interface",
  items: [
    { slug: "interface" },
    { slug: "interface/screen-map" },
    { slug: "interface/research" },
    { slug: "interface/touch" },
    { slug: "interface/buttons" },
    { slug: "interface/three-buttons" },
  ],
},
```

After the move this directory can be deleted: the source of truth is the site and `docs/ui/`.
