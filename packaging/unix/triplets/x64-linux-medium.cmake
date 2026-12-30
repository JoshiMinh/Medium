# Copyright © 2026 StackBase Inc. All rights reserved.
# Libraries that FFmpeg links into itself, for Linux.
set(VCPKG_TARGET_ARCHITECTURE x64)
set(VCPKG_CRT_LINKAGE dynamic)
set(VCPKG_LIBRARY_LINKAGE static)
set(VCPKG_CMAKE_SYSTEM_NAME Linux)
set(VCPKG_BUILD_TYPE release)
# libaom only encodes: dav1d decodes AV1.
if(PORT STREQUAL "aom")
    list(APPEND VCPKG_CMAKE_CONFIGURE_OPTIONS -DCONFIG_AV1_DECODER=0)
endif()
