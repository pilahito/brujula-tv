# Brújula TV · Android

Cliente Kotlin/Jetpack Compose para el motor `tv_optimizer_core`. La interfaz no ejecuta ADB ni decide qué paquetes se pueden tocar. Configura la ruta Wi-Fi, presenta el plan Rust antes de cambios y pide confirmación para restaurar o instalar. No actúa sobre Samsung Tizen; solo lo distingue durante el descubrimiento y enlaza la ayuda oficial de SmartThings.

## Compilar

Android SDK Platform 34, Build Tools 34.0.0, JDK 17 o superior y el NDK que especifique el motor.

1. Compila `libtv_optimizer_core.so` para Android y copia cada ABI compilada a `app/src/main/jniLibs/<ABI>/`. ARM64 usa `arm64-v8a`. No sustituyas la biblioteca Android con una biblioteca Linux.
2. Configura `ANDROID_HOME` o el `sdk.dir` local. Ejecuta `./gradlew :app:testDebugUnitTest :app:assembleDebug`.
3. El APK de depuración sale en `app/build/outputs/apk/debug/app-debug.apk`. Sin SO compatible solo se muestra un error: las acciones de red quedan bloqueadas.

El puente es el método estático `NativeEngine.nativeRequest(String)` de `app.pilahito.tvdebloater.engine`. Cada solicitud JSON devuelve `{"ok":true,"result":...}` o un error. No hay un modo alternativo que ejecute comandos si el motor no carga.

## Uso y límites

- Usa la depuración inalámbrica que tú activaste en tu TV. El puerto de emparejamiento no es el puerto de conexión. Brújula TV acepta una IPv4 privada directamente alcanzable por una interfaz Wi-Fi local; no usa datos móviles ni VPN para la conexión. La opción ADB clásico es manual y no participa en la automatización.
- El inventario y los resultados se solicitan cuando pulsas sus controles. Previsualizar no aplica el plan. Solo se puede aplicar el plan visible que confirmaste.
- La automatización de animaciones requiere un consentimiento separado y la misma Wi-Fi y punto de acceso guardados, además de la identidad de la TV verificada por el motor. Android puede ocultar esos identificadores si no tiene permiso de ubicación o está apagada. La app guarda un hash local de la Wi-Fi, no el nombre de la red ni los códigos de emparejamiento. WorkManager realiza una comprobación periódica; el sistema elige el momento exacto. No instala ni desactiva aplicaciones.
- Para un APK, descarga y revisa primero. Android comprueba el paquete, la firma y el hash del archivo. Solo se envía al TV con la huella SHA‑256 del firmante que aprobaste a partir de otra referencia de confianza. Si no dispones de ella, no se instala desde la app.
