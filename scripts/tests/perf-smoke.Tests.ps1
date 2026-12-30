# Pester 5 tests for scripts/perf-smoke.ps1's budget arithmetic (FEAT-0015).
# The measurement itself needs a running host and is checked by running it.
#
#   pwsh -c 'Invoke-Pester scripts/tests'

BeforeAll {
  . (Join-Path $PSScriptRoot '..' 'perf-smoke.ps1')
}

Describe 'Test-PerfBudget' {
  It 'passes a figure inside its budget' {
    Test-PerfBudget 39.9 40 0.2 | Should -Be 'ok'
    Test-PerfBudget 40 40 0.2 | Should -Be 'ok'
  }
  It 'warns past the budget but inside the margin' {
    Test-PerfBudget 47 40 0.2 | Should -Be 'over'
    Test-PerfBudget 48 40 0.2 | Should -Be 'over'
  }
  It 'fails past the budget plus the margin' {
    Test-PerfBudget 48.1 40 0.2 | Should -Be 'fail'
    Test-PerfBudget 0.61 0.5 0.2 | Should -Be 'fail'
  }
}

Describe 'ConvertTo-FourCorePercent' {
  It 'expresses CPU time on a 4-core basis' {
    [math]::Round((ConvertTo-FourCorePercent 1.2 60), 9) | Should -Be 0.5
    ConvertTo-FourCorePercent 0.047 60 | Should -BeLessThan 0.02
  }
}

# BUG-0012: Windows' CPU time read such a load as anything from nothing to
# twice what it is.
Describe 'Zenith.Cycles' {
  It 'counts a load of short pieces for what it is' {
    Initialize-CycleCount
    $perSecond = [Zenith.Cycles]::PerSecond()
    $me = Get-Process -Id $PID
    $from = [Zenith.Cycles]::Of($me)
    $worked, $cycles = [Zenith.Cycles]::Load(2000, 20, 3000)
    $whole = ([Zenith.Cycles]::Of($me) - $from) / $perSecond
    $worked | Should -BeGreaterThan 0.1
    # The thread that worked, within 0.3 % of a 4-core PC; waking up costs it
    # a little too.
    $off = ConvertTo-FourCorePercent ($cycles / $perSecond - $worked) 3
    [math]::Abs($off) | Should -BeLessThan 0.3
    # None of it is missing from the whole process, which has PowerShell's
    # own threads besides.
    $whole | Should -BeGreaterThan ($worked * 0.95)
  }
}
