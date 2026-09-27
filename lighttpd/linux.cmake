set(CMAKE_C_COMPILER gcc CACHE STRING "")
set(CMAKE_CXX_COMPILER g++ CACHE STRING "")

set(CMAKE_C_FLAGS "-static-pie" CACHE STRING "")
set(CMAKE_CXX_FLAGS "-static-pie" CACHE STRING "")
set(CMAKE_EXE_LINKER_FLAGS "-fpie -pie -static-pie" CACHE STRING "")

include(${CMAKE_CURRENT_LIST_DIR}/options.cmake)
