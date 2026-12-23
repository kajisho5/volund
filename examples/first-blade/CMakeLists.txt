# IDE で開くとき用。-DVOLUND_DIR=<VOLUND のフォルダ> を付ける。ふだんは volund forge を使う
cmake_minimum_required(VERSION 3.21)
include("${VOLUND_DIR}/cmake/volund.cmake")
project(first_blade LANGUAGES CXX)
volund_add_plugin()
