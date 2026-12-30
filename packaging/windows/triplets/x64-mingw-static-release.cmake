# Copyright © 2026 StackBase Inc. All rights reserved.
# Libraries that FFmpeg links into itself, for Windows. vcpkg's triplet of the same name, and one
# more option for libaom.
set(VCPKG_TARGET_ARCHITECTURE x64)
set(VCPKG_CRT_LINKAGE dynamic)
set(VCPKG_LIBRARY_LINKAGE static)
set(VCPKG_ENV_PASSTHROUGH_UNTRACKED PATH)
set(VCPKG_CMAKE_SYSTEM_NAME MinGW)
set(VCPKG_BUILD_TYPE release)
# libaom only encodes: dav1d decodes AV1.
if(PORT STREQUAL "aom")
    list(APPEND VCPKG_CMAKE_CONFIGURE_OPTIONS -DCONFIG_AV1_DECODER=0)
endif()
