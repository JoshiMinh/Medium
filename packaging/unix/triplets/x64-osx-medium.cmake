# Copyright © 2026 StackBase Inc. All rights reserved.
# Libraries that FFmpeg links into itself, for Macs with Intel processors.
set(VCPKG_TARGET_ARCHITECTURE x64)
set(VCPKG_CRT_LINKAGE dynamic)
set(VCPKG_LIBRARY_LINKAGE static)
set(VCPKG_CMAKE_SYSTEM_NAME Darwin)
set(VCPKG_OSX_ARCHITECTURES x86_64)
set(VCPKG_OSX_DEPLOYMENT_TARGET 13.0)
set(VCPKG_BUILD_TYPE release)
# libaom only encodes: dav1d decodes AV1.
if(PORT STREQUAL "aom")
    list(APPEND VCPKG_CMAKE_CONFIGURE_OPTIONS -DCONFIG_AV1_DECODER=0)
endif()
