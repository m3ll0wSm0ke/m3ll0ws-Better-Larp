-- Better Larp's benchmark: the launcher types "go <scene> [seconds]" on this server's console, one part after another.
RegisterCommand('go', function(_, args)
    TriggerClientEvent('bench:go', -1, args[1] or 'ride', GetConvar('bench_spot', '-1079,-268,0,0'), args[2])
end, true)
-- Between measured parts only, the launcher says in the chat how long the run still takes ("say 4 min left").
RegisterCommand('say', function(_, args)
    TriggerClientEvent('chat:addMessage', -1, 'Benchmark: ' .. table.concat(args, ' '))
end, true)
