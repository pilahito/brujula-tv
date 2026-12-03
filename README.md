# Brújula TV

App Android para encontrar televisores en la red local y ajustar **Android TV / Google TV** con ADB autorizado. El núcleo `tv_optimizer_core` es Rust asíncrono con Tokio. La interfaz mínima usa Jetpack Compose; Kotlin delega la lógica en Rust y utiliza APIs nativas para permisos, Wi-Fi, WorkManager y comprobar el firmante de un APK.

**Estado:** versión preliminar 0.1.0. Incluye pruebas del núcleo y un proyecto Android reproducible. No se ha comprobado el emparejamiento, la instalación de APK ni el cambio de ajustes en un televisor físico.

## Vista previa del rediseño

Maquetas de interfaz, no capturas de un dispositivo físico.

![Radar y optimización](docs/previews/radar-optimizar.png)

![Mando Samsung y DNS](docs/previews/samsung-dns.png)

[Referencias de código abierto y criterios de compatibilidad](docs/comunidad.md).

## Compatibilidad

| Dispositivo | Detectar | Operar |
| --- | --- | --- |
| Android TV / Google TV con depuración inalámbrica que anuncie ADB | mDNS; también IP y puerto manuales | Código de emparejamiento, TLS, vista previa, cambios y restauración |
| Android TV con ADB TCP clásico y autorización RSA | mDNS si lo anuncia o entrada manual | Solo acciones manuales; el tráfico clásico no va cifrado |
| Samsung con Tizen, incluido **UE50AU7105KXXC** | SSDP si la TV anuncia sus servicios | Mando local experimental si la TV acepta el permiso en pantalla: navegación, inicio, atrás, volumen y silencio. No incluye debloat ni APK. |
| Otros televisores inteligentes | Inventario aproximado si se anuncian por SSDP | Sin ADB a menos que Android TV esté confirmado |

No hay un radar universal: el aislamiento de clientes, las VLAN, el modo reposo y las restricciones del fabricante pueden ocultar anuncios. Brújula TV no sondea rangos de IP. Solo usa IPv4 privada en Wi-Fi local. [Google documenta](https://developer.android.com/tools/adb) el emparejamiento inalámbrico para TV a partir de Android 13 en equipos compatibles; que exista en teléfonos desde Android 11 no garantiza que esté en tu TV. El puerto del diálogo del código no es el puerto principal de conexión.

## Uso

1. Activa tú la depuración inalámbrica en las opciones de desarrollador de tu TV y sitúa el móvil en su misma Wi-Fi. Nunca abras ADB en el router.
2. Pulsa **Detectar televisores**. En Android TV, introduce el código de seis cifras y el puerto del diálogo; luego confirma la conexión al puerto principal. La primera conexión TLS conserva la huella y rechaza cambios posteriores. La app no guarda el código de emparejamiento.
3. Pulsa **Vista previa**. Marca solo los paquetes que quieras cambiar. Los perfiles de marca solo ofrecen paquetes detectados y ciertos componentes se listan como protegidos. El launcher original requiere FLauncher instalado y elegido como Inicio predeterminado; se verifica antes de desactivarlo.
4. **Modo fluidez** pone las animaciones a 0.5×. Acorta transiciones; no aumenta los FPS ni cambia resolución. **Restaurar** devuelve los valores originales, incluido el estado de cada paquete. Si otro cambio externo alteró un valor después de aplicar, Brújula TV no lo sobrescribe.
5. La automatización de **WorkManager** es voluntaria, usa la identidad del televisor y la Wi-Fi guardada, y solo aplica animaciones. Puede tardar más de 15 minutos según Android; no instala APK ni desactiva paquetes en segundo plano. En una Wi-Fi mallada, un cambio de punto de acceso puede pedir guardar de nuevo la autorización. Desactivar la depuración en la TV revoca el acceso operativo.

## Mando Samsung experimental

El mando Rust usa el canal local WSS del televisor en el puerto 8002. Confirma la TV en pantalla para guardar su autorización. La primera conexión conserva la huella TLS del equipo; un certificado diferente se rechaza. Solo admite botones ordinarios. No hay control automático ni acceso a apps, ajustes de servicio o APK en Tizen. Si no aparece la confirmación, utiliza [SmartThings](https://www.samsung.com/es/support/model/UE50AU7105KXXC/) como alternativa oficial.

Referencias de interoperabilidad: [samsung-tv-ws-api](https://github.com/xchwarze/samsung-tv-ws-api), [integración Samsung de Home Assistant](https://www.home-assistant.io/integrations/samsungtv/) y [pruebas comunitarias AU7100/AU8000](https://github.com/Gathin23/cleanyourtv/issues/441). Reimplementación independiente en Rust; esos informes no verifican esta app ni el UE50AU7105KXXC exacto. Para Android TV, [TVSlim](https://github.com/jolabs40/TVSlim#compatibility) y [Kermes TV](https://github.com/kermes/kermes-tv#supported-tvs) son referencias de compatibilidad; no se importan listas a ciegas.

## AdGuard y Pi-hole

La pestaña DNS muestra los valores de [AdGuard DNS](https://adguard-dns.io/es/public-dns.html), su variante familiar o **Mi Pi-hole**. Para Samsung, usa la IP local del Pi-hole en **Estado de red → Configuración IP → DNS manual**, sin cambiar la IP del televisor ni el router. En equipos Android que admitan DNS privado, el nombre de host requiere DNS sobre TLS con certificado válido. Tener un panel web HTTPS no lo activa. Brújula TV guarda los datos opcionales en el teléfono y nunca edita DNS por su cuenta. [Documentación Pi-hole](https://docs.pi-hole.net/main/post-install/).

La prueba de AdGuard consulta un dominio de ejemplo **desde el móvil**; no comprueba el DNS activo en la tele. El filtrado de dominios [no bloquea de forma fiable los anuncios de YouTube](https://adguard.com/en/support/adguard-mini-android/about/about_the_settings/video_browser/youtube_hard_to_block.html).

## Descargas verificadas

Solo se consultan los lanzamientos de [FLauncher](https://github.com/osrosal/flauncher/releases) (el fork enlazado antiguamente como CocoCR300) y [SmartTube](https://github.com/yuliskov/SmartTube/releases). Cada activo admitido tiene una versión y SHA-256 revisados en el código; si el editor publica otra versión, no se toma automáticamente como confiable. La ABI es la de la TV, no la del móvil. El instalador comprueba el identificador de paquete y el certificado actual. Debes aportar el SHA-256 del certificado de una referencia independiente; no confíes en la huella que aparece solo por haber descargado un archivo. Brújula TV no reemplaza ni desinstala ediciones anteriores.

## Directorios

```text
core/
  Cargo.toml, Cargo.lock
  src/adb.rs            ADB/TLS, RSA, emparejamiento, shell, instalación
  src/mdns.rs           ADB mDNS + inventario SSDP
  src/github.rs         descargas con progreso, límites y comprobaciones
  src/optimizer.rs      reglas, planes, diario y restauración
  src/samsung.rs        mando Samsung Tizen voluntario por WSS
  src/dns.rs            guía de AdGuard/Pi-hole y prueba del resolvedor público
  src/lib.rs            puente Android y coordinación Rust
android/
  app/build.gradle.kts
  app/src/main/AndroidManifest.xml
  app/src/main/java/app/pilahito/tvdebloater/
  app/src/main/res/drawable/nexos_tv.xml
  gradle/wrapper/
scripts/build-android.sh
```

## Compilar un APK de prueba ARM64

Linux o macOS y un JDK 17/21. Instala el [SDK de Android](https://developer.android.com/tools/sdkmanager), NDK **27.3.13750724 (r27d)**, plataformas Android 34, Build Tools 34.0.0 y Rust estable con el destino Android. La app usa API mínima 26 y Gradle 8.9.

```bash
git clone https://github.com/pilahito/brujula-tv.git
cd brujula-tv
export JAVA_HOME=/ruta/a/jdk-17
export ANDROID_HOME="$HOME/Android/Sdk"
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$PATH"
sdkmanager "platforms;android-34" "build-tools;34.0.0" "platform-tools" "ndk;27.3.13750724"
sdkmanager --licenses
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.3.13750724"
rustup target add aarch64-linux-android
cargo test --manifest-path core/Cargo.toml --locked
GRADLE_BIN="$PWD/android/gradlew" bash scripts/build-android.sh
```

El APK de depuración aparece en `android/app/build/outputs/apk/debug/app-debug.apk`. Instálalo **en el teléfono**, no en el televisor: `adb install -r android/app/build/outputs/apk/debug/app-debug.apk`. Android puede rechazar una actualización si el APK anterior se firmó con otra clave. No desinstales una copia que contenga diarios de restauración sin revertir antes tus cambios en la TV.

## Integrar el núcleo con UniFFI

El APK de referencia usa un puente JNI pequeño para evitar una dependencia extra en la interfaz. El mismo núcleo expone también `request_json` con [UniFFI](https://mozilla.github.io/uniffi-rs/latest/tutorial/foreign_language_bindings.html) para integrar otras interfaces Kotlin:

```bash
cd core
cargo build --locked --features uniffi-bindings
cargo run --locked --features uniffi-cli --bin uniffi-bindgen -- \
  generate --library target/debug/libtv_optimizer_core.so --language kotlin --out-dir target/kotlin
```

Ejecuta las llamadas bloqueantes fuera del hilo de UI. El código de la interfaz sigue siendo responsable de enlazar la operación a la Wi-Fi permitida y de verificar los APK con PackageManager.
