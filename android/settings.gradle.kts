pluginManagement {
    repositories {
        val cache = System.getenv("BRUJULA_MAVEN_CACHE")
        if (cache == "http://127.0.0.1:18739") {
            for (repo in listOf("google", "central", "plugins")) maven("$cache/$repo") {
                isAllowInsecureProtocol = true
                if (repo == "google") content {
                    includeGroupByRegex("(androidx|com[.]android|com[.]google[.]android|com[.]google[.]testing)([.].*)?")
                }
            }
        } else {
            google {
                content { includeGroupByRegex("(androidx|com[.]android|com[.]google[.]android|com[.]google[.]testing|com[.]google[.]firebase|com[.]google[.]gms)([.].*)?") }
            }
            mavenCentral(); gradlePluginPortal()
        }
    }
    resolutionStrategy.eachPlugin {
        if (requested.version != null) when (requested.id.id) {
            "com.android.application" -> useModule("com.android.tools.build:gradle:${requested.version}")
            "org.jetbrains.kotlin.android" -> useModule("org.jetbrains.kotlin:kotlin-gradle-plugin:${requested.version}")
            "org.jetbrains.kotlin.plugin.compose" -> useModule("org.jetbrains.kotlin:compose-compiler-gradle-plugin:${requested.version}")
        }
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        val cache = System.getenv("BRUJULA_MAVEN_CACHE")
        if (cache == "http://127.0.0.1:18739") {
            for (repo in listOf("google", "central")) maven("$cache/$repo") {
                isAllowInsecureProtocol = true
                if (repo == "google") content {
                    includeGroupByRegex("(androidx|com[.]android|com[.]google[.]android|com[.]google[.]testing)([.].*)?")
                }
            }
        } else {
            google {
                content { includeGroupByRegex("(androidx|com[.]android|com[.]google[.]android|com[.]google[.]testing|com[.]google[.]firebase|com[.]google[.]gms)([.].*)?") }
            }
            mavenCentral()
        }
    }
}
rootProject.name = "Brújula TV"
include(":app")
