# Keep annotations, generic signatures, and inner class metadata needed by JNA, UniFFI, and kotlinx.serialization
-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod

# JNA & UniFFI bindings
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.Library { *; }
-keep class * implements com.sun.jna.Callback { *; }
-keep class * extends com.sun.jna.Structure {
    public <fields>;
    public <init>(...);
    <fields>;
}
-keepclassmembers @com.sun.jna.Structure$FieldOrder class * {
    <fields>;
}
-keep class uniffi.sona_uniffi_bind.UniffiLib { *; }
-keep class uniffi.sona_uniffi_bind.UniffiLib$** { *; }
-keep class uniffi.sona_uniffi_bind.IntegrityCheckingUniffiLib { *; }
-keep class uniffi.sona_uniffi_bind.IntegrityCheckingUniffiLib$** { *; }
-dontwarn java.awt.**
-dontwarn javax.swing.**
-dontwarn java.lang.invoke.**
-dontwarn com.sun.jna.**

# Rust JNI entrypoints & rustls-platform-verifier JVM callbacks
-keep class org.rustls.platformverifier.** { *; }
-keepclasseswithmembers class com.sona.android.app.SonaApplication {
    native <methods>;
}

# WorkManager workers (persisted by class name in WorkManager SQLite db)
-keep class * extends androidx.work.ListenableWorker { *; }

# kotlinx.serialization
-keepattributes RuntimeVisibleAnnotations,AnnotationDefault
-keepclassmembers class * {
    @kotlinx.serialization.Serializable <fields>;
}
-keep,includedescriptorclasses class com.sona.android.**$$serializer { *; }
-keepclassmembers class com.sona.android.** {
    *** Companion;
}
-keepclasseswithmembers class com.sona.android.** {
    kotlinx.serialization.KSerializer serializer(...);
}
