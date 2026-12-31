#!/bin/sh
# Installs the release AAR into the local Maven repository.
# JitPack sets GROUP, ARTIFACT and VERSION (the tag, such as v0.4.1).
set -eu

curl -fL --retry 3 -o ttyusb.aar \
    "https://github.com/Jobians/termux-ttyusb/releases/download/$VERSION/ttyusb-${VERSION#v}.aar"

cat > release.pom <<POM
<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>$GROUP</groupId>
  <artifactId>$ARTIFACT</artifactId>
  <version>$VERSION</version>
  <packaging>aar</packaging>
  <licenses>
    <license><name>GPL-2.0-or-later</name></license>
  </licenses>
  <dependencies>
    <dependency>
      <groupId>org.jetbrains.kotlin</groupId>
      <artifactId>kotlin-stdlib</artifactId>
      <version>2.0.21</version>
    </dependency>
  </dependencies>
</project>
POM

mvn install:install-file -Dfile=ttyusb.aar -DpomFile=release.pom