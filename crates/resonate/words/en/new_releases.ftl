nothing-new = nothing new from the artists held; `resonate new --look` asks MusicBrainz
nobody-due = every artist held was asked within the last day; nothing was asked
looked = { $asked ->
    [one] { $asked } artist asked
   *[other] { $asked } artists asked
}, { $found ->
    [one] { $found } new release found
   *[other] { $found } new releases found
}
wanted = wanted { $songs ->
    [one] { $songs } song
   *[other] { $songs } songs
} of { $title } by { $artist }
fetched-by-the-next-poll = `resonate poll` fetches what is wanted
new-from = New from { $artist }
new-releases-found = { $count ->
    [one] { $count } new release
   *[other] { $count } new releases
}
title-by = { $title } by { $artist }
and-more = and { $count } more under Suggestions
