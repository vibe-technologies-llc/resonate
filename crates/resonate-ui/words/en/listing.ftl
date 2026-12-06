problem = Problem
done = Done
note = Note
reads = Reads
plays = { $count ->
    [one] { $count } play
   *[other] { $count } plays
}
title = Title
artist = Artist
album = Album
format = Format
length = Length
sort-by-number = Sort by album order
sort-by-marked = Sort by when it was marked a favourite
sort-by-title = Sort by title
sort-by-artist = Sort by artist
sort-by-album = Sort by album
sort-by-format = Sort by format, lossless and high resolution first
sort-by-length = Sort by length
