# AndroidRuntimeHost methods are resolved by Rust through JNI GetMethodID.
# Their Java names and descriptors are an ABI shared with the native bridge.
-keepclassmembers class app.operit.AndroidRuntimeHost {
    public *** *(...);
}

# OperitRuntimeNative methods are exported by liboperit_flutter_bridge with exact JNI symbol names.
-keep class app.operit.OperitRuntimeNative {
    *;
}
# Native completion resolves this method on the Kotlin callback implementation.
-keep interface app.operit.OperitRuntimeNative$Completion { *; }
-keepclassmembers class * implements app.operit.OperitRuntimeNative$Completion {
    public void complete(long, java.lang.String, java.lang.String);
}
-keep class app.operit.AndroidDocumentFileSystem { native <methods>; }
-keep class app.operit.PeerDocuments { native <methods>; }

# Shizuku's direct process API launches this standalone terminal entry point by name.
-keep class app.operit.AndroidTerminalProcess {
    *;
}

# Shizuku prepares the verified MT libraries under its own shell identity.
-keep class app.operit.MtTerminalExtension {
    public static void main(java.lang.String[]);
}

# Root launches the managed rootfs entry point by its exact JVM name.
-keep class app.operit.AndroidTerminalStorage {
    *;
}

# Root launches the chroot identity boundary by its exact JVM and JNI names.
-keep class app.operit.AndroidChrootProcess {
    *;
}

# Sherpa ONNX JNI resolves binding classes, constructors, fields, and methods by exact JVM names.
-keep class com.k2fsa.sherpa.onnx.** {
    *;
}
