val isCi = System.getenv("CI")
    ?.let { it.equals("true", ignoreCase = true) || it == "1" } == true
val cnDisabled = System.getenv("USE_CN_MIRROR")
    ?.let { it.equals("false", ignoreCase = true) || it == "0" } == true
val useCnMirror = !isCi && !cnDisabled

allprojects {
    repositories {
        if (useCnMirror) {
            maven { url = uri("https://maven.aliyun.com/repository/google") }
            maven { url = uri("https://maven.aliyun.com/repository/public") }
            maven { url = uri("https://storage.flutter-io.cn/download.flutter.io") }
        }
        google()
        mavenCentral()
    }
}

val newBuildDir: Directory =
    rootProject.layout.buildDirectory
        .dir("../../build")
        .get()
rootProject.layout.buildDirectory.value(newBuildDir)

subprojects {
    val newSubprojectBuildDir: Directory = newBuildDir.dir(project.name)
    project.layout.buildDirectory.value(newSubprojectBuildDir)
}
subprojects {
    project.evaluationDependsOn(":app")
}

tasks.register<Delete>("clean") {
    delete(rootProject.layout.buildDirectory)
}
