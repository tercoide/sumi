# Arquitectura de sumi-2d

| Diagrama | Qué muestra |
|---|---|
| [sumi-2d-modulos.svg](sumi-2d-modulos.svg) | Los cuatro crates (`s2d-app`, `s2d-core`, `s2d-dxf`, `s2d-render`), los módulos de cada uno y lo que se usa de `shared/` |
| [sumi-2d-funcionamiento.svg](sumi-2d-funcionamiento.svg) | El camino de un cuadro: ratón → snap → grilla/orto → herramienta → `Doc` → chunks → GPU → pantalla; y abrir/guardar, imprimir, Caddy y recuperación |

Dependencias entre crates (de quien usa a quien es usado):

```
s2d-app ──► s2d-core ◄── s2d-dxf
   │            ▲
   │            └──────── s2d-render
   └──► sumi-recent, sumi-report   (shared/);  build.rs ──► sumi-version
```

`s2d-core` no depende de ningún otro crate del suite: no sabe de ventanas, de la GPU ni de archivos.
