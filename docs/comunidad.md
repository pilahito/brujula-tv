# Referencias de la comunidad

Las referencias son para contrastar compatibilidad y mejorar el diseño. Brújula TV no descarga scripts de estos proyectos, no importa listas de paquetes sin revisión y no modifica dispositivos a partir de una detección.

| Proyecto | Qué aporta | Qué se puede comprobar |
| --- | --- | --- |
| [libadb](https://github.com/tarigo/libadb) | Cliente ADB nativo usado por el núcleo Rust | La versión fijada compila en el proyecto; las pruebas propias no equivalen a probar todos los televisores. |
| [samsung-tv-ws-api](https://github.com/xchwarze/samsung-tv-ws-api) y [Homebridge Samsung Tizen](https://github.com/tavicu/homebridge-samsung-tizen) | Referencias del control local que pide permiso en pantalla | WSS y teclas básicas en equipos que lo admiten. Esta app reimplementa lo necesario en Rust, sin importar listas, tokens ni rutinas de inicio. |
| [Kermes TV](https://github.com/kermes/kermes-tv#supported-tvs) y [TVSlim](https://github.com/jolabs40/TVSlim#compatibility) | Compatibilidad y riesgos por fabricante/firmware | Las pruebas de sus autores son específicas de sus equipos. Un paquete no revisado no se debería aplicar a otros modelos por parecido del nombre. |
| [androidtvremote2](https://github.com/tronikos/androidtvremote2) y [Android TV Remote de Home Assistant](https://www.home-assistant.io/integrations/androidtv_remote/) | Posible mando separado de ADB con PIN en la pantalla | Requiere Android TV Remote Service. Es una ruta futura: Brújula TV todavía no implementa ese protocolo. |
| [Open TV Remote](https://github.com/iamnbutler/open-tv-remote) | Separar controles por plataforma | Referencia para no mezclar inventario, emparejamiento, mando y cambios del sistema. |

## Criterios para incorporar mejoras

- Verificar la fuente y la licencia antes de copiar o enlazar código. Un repositorio público no garantiza compatibilidad ni seguridad.
- Separar **detectado**, **emparejado**, **autorizado** y **conectado**. Una detección no habilita acciones.
- Limitar el mando a operaciones ordinarias y conservar el permiso explícito en el televisor. No dar por verificado el modelo Samsung AU7105 exacto.
- Mostrar el motivo de un paquete protegido y conservar el valor original de lo que se cambió.
- No publicar direcciones, tokens, certificados privados, registros de red ni configuraciones de DNS personales.
