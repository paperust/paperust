# Страницы для сайта документации

Готовые страницы Starlight для репозитория `paperust-site` — английские версии документов
[`../ui/`](../ui/README.md). Здесь они лежат, пока не перенесены в сайт.

Перенос:

```sh
cp -R docs/site/interface ../paperust-site/src/content/docs/
```

и группа в `sidebar` файла `astro.config.mjs` сайта, после `Guides`:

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

После переноса этот каталог можно удалить: источник истины — сайт и `docs/ui/`.
