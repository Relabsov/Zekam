# Zekam Release ProGuard/R8 rules
-keepattributes *Annotation*, Signature, InnerClasses, EnclosingMethod

# Keep kotlinx.serialization & Zekam API DTOs
-keep class com.soubhagyajit.awa.camera.LensInfo { *; }
-keep class com.soubhagyajit.awa.camera.LensInfo$$serializer { *; }
-keep class com.soubhagyajit.awa.server.VideoStreamServer$FeaturesResponse { *; }
-keep class com.soubhagyajit.awa.server.VideoStreamServer$FeaturesResponse$$serializer { *; }
-keep class com.soubhagyajit.awa.server.VideoStreamServer$SettingsResponse { *; }
-keep class com.soubhagyajit.awa.server.VideoStreamServer$SettingsResponse$$serializer { *; }
-keep class com.soubhagyajit.awa.server.VideoStreamServer$SettingsUpdateRequest { *; }
-keep class com.soubhagyajit.awa.server.VideoStreamServer$SettingsUpdateRequest$$serializer { *; }

-keep,includedescriptorclasses class com.soubhagyajit.awa.**$$serializer { *; }
-keepclassmembers class com.soubhagyajit.awa.** {
    *** Companion;
}
-keepclasseswithmembers class com.soubhagyajit.awa.** {
    kotlinx.serialization.KSerializer serializer(...);
}

# Ktor CIO & Coroutines
-dontwarn io.ktor.**
-dontwarn org.slf4j.**
-dontwarn kotlinx.atomicfu.**
-dontwarn java.lang.instrument.**
-keep class io.ktor.** { *; }
